//! Previews in Discord's embed shape, built from the Open Graph tags of a
//! mirror's page.

use crate::{
   ToJson,
   post::Post,
   sunbird::plugin::http::{
      FetchError,
      Method,
      Request,
      Response,
      fetch,
   },
};

/// Mirrors send people on to the original site and answer bots with the tags.
const AGENT: &str = "Mozilla/5.0 (compatible; SunbirdBot/1.0; +https://sunbird.tools)";
/// The bytes of a page read. Its tags come first.
const LONGEST: usize = 1 << 20;
/// Discord's own limits on an embed's texts, in characters.
const TITLE: usize = 256;
const DESCRIPTION: usize = 4096;
/// The longest side believed of a picture or video.
const WIDEST: u32 = 1 << 14;

#[derive(Clone, sunbird_sdk::ToJson)]
struct Provider {
   name: String,
}

#[derive(Clone, sunbird_sdk::ToJson)]
struct Media {
   url:       String,
   proxy_url: String,
   width:     u32,
   height:    u32,
}

impl Media {
   fn new(url: String, size: Size) -> Self {
      Self {
         proxy_url: url.clone(),
         url,
         width: size.width,
         height: size.height,
      }
   }
}

#[derive(Clone, sunbird_sdk::ToJson)]
pub struct Preview {
   #[json(rename = "type")]
   kind:        String,
   url:         String,
   #[json(skip_if_none)]
   title:       Option<String>,
   #[json(skip_if_none)]
   description: Option<String>,
   #[json(skip_if_none)]
   color:       Option<u32>,
   #[json(skip_if_none)]
   provider:    Option<Provider>,
   #[json(skip_if_none)]
   image:       Option<Media>,
   #[json(skip_if_none)]
   thumbnail:   Option<Media>,
   #[json(skip_if_none)]
   video:       Option<Media>,
}

impl Preview {
   /// Its JSON, heading to `link`.
   pub fn json_for(&self, link: &str) -> String {
      let mut preview = self.clone();
      link.clone_into(&mut preview.url);
      preview.to_json()
   }
}

#[derive(Clone, Copy)]
struct Size {
   width:  u32,
   height: u32,
}

struct Video {
   url:  String,
   size: Size,
}

struct Picture {
   url:  String,
   /// As the page gives it, which many don't.
   size: Option<Size>,
}

/// What pages about one link say, each adding what the ones before it left out.
#[derive(Default)]
pub struct Page {
   title:       Option<String>,
   description: Option<String>,
   color:       Option<u32>,
   site:        Option<String>,
   video:       Option<Video>,
   picture:     Option<Picture>,
   /// The page wants its picture small, beside the text.
   small:       bool,
}

impl Page {
   /// Whether another page has nothing to add.
   pub const fn complete(&self) -> bool {
      self.title.is_some()
         && self.picture.is_some()
         && (self.video.is_some() || self.description.is_some())
   }

   /// Adds what the page at `url` says about `post`, or an error when asking
   /// again may go better.
   pub async fn ask(&mut self, url: &str, post: &Post) -> Result<(), String> {
      match get(url).await {
         Ok(response) if response.status == 200 => {
            let page = &response.body[..response.body.len().min(LONGEST)];
            self.add(Self::parse(&String::from_utf8_lossy(page), url, post));
            Ok(())
         },
         Ok(response) if response.status == 429 || response.status >= 500 => {
            Err(format!("status {}", response.status))
         },
         // A redirect off https stays one.
         Ok(_) | Err(FetchError::BadUrl | FetchError::TooLarge) => Ok(()),
         Err(err) => Err(err.to_string()),
      }
   }

   fn add(&mut self, other: Self) {
      if self.picture.is_none() {
         self.picture = other.picture;
         self.small = other.small;
      }
      self.title = self.title.take().or(other.title);
      self.description = self.description.take().or(other.description);
      self.color = self.color.or(other.color);
      self.site = self.site.take().or(other.site);
      self.video = self.video.take().or(other.video);
   }

   fn parse(page: &str, from: &str, post: &Post) -> Self {
      let tags = Tags::of(page);
      let text = |name, most| {
         let text = tags.get(name)?.chars().take(most).collect::<String>();
         // Discord draws Markdown here, and a post's `[text](link)` could pass
         // one link off as another.
         Some(text.replace("](", "]\u{200b}("))
      };
      let link = |name| tags.get(name).and_then(|url| post.media(url, from));
      let size = |width, height| {
         let side = |name| {
            tags
               .get(name)?
               .parse::<u32>()
               .ok()
               .filter(|side| (1..=WIDEST).contains(side))
         };
         Some(Size {
            width:  side(width)?,
            height: side(height)?,
         })
      };
      let video = link("og:video:secure_url").or_else(|| link("og:video"));
      Self {
         title:       text("og:title", TITLE),
         description: text("og:description", DESCRIPTION),
         color:       tags
            .get("theme-color")
            .and_then(|color| u32::from_str_radix(color.strip_prefix('#')?, 16).ok()),
         site:        text("og:site_name", TITLE),
         video:       video.map(|url| {
            let size = size("og:video:width", "og:video:height").unwrap_or(Size {
               width:  1280,
               height: 720,
            });
            Video { url, size }
         }),
         picture:     link("og:image").map(|url| {
            Picture {
               url,
               size: size("og:image:width", "og:image:height"),
            }
         }),
         small:       tags.get("twitter:card") == Some("summary"),
      }
   }

   /// The preview drawn from it, `None` when it holds too little. Clears
   /// `settled` when its picture's size is a guess that asking again may
   /// better.
   pub async fn preview(self, settled: &mut bool) -> Option<Preview> {
      if self.description.is_none() && self.picture.is_none() && self.video.is_none() {
         return None;
      }
      let picture = match self.picture {
         Some(Picture { url, size }) => {
            let size = match size {
               Some(size) => Some(size),
               None => {
                  match measure(&url).await {
                     Ok(size) => size,
                     Err(()) => {
                        *settled = false;
                        None
                     },
                  }
               },
            };
            // Discord stretches a picture to the size it is told.
            let size = size.unwrap_or(if self.small {
               Size {
                  width:  200,
                  height: 200,
               }
            } else {
               Size {
                  width:  1200,
                  height: 675,
               }
            });
            Some(Media::new(url, size))
         },
         None => None,
      };
      let (image, thumbnail) = if self.video.is_some() || self.small {
         (None, picture)
      } else {
         (picture, None)
      };
      Some(Preview {
         kind: "rich".to_owned(),
         url: String::new(),
         title: self.title,
         description: self.description,
         color: self.color,
         provider: self.site.map(|name| Provider { name }),
         image,
         thumbnail,
         video: self.video.map(|video| Media::new(video.url, video.size)),
      })
   }
}

async fn get(url: &str) -> Result<Response, FetchError> {
   fetch(Request {
      method:  Method::Get,
      url:     url.to_owned(),
      headers: vec![("User-Agent".to_owned(), AGENT.to_owned())],
      body:    None,
   })
   .await
}

/// The size of the picture at `url`, `None` for one that is no JPEG or PNG, or
/// an error when it didn't load.
async fn measure(url: &str) -> Result<Option<Size>, ()> {
   match get(url).await {
      Ok(response) if response.status == 200 => Ok(size_of(&response.body)),
      _ => Err(()),
   }
}

fn size_of(image: &[u8]) -> Option<Size> {
   let short = |at: usize| {
      let bytes = image.get(at..at + 2)?;
      Some(u32::from(bytes[0]) << 8 | u32::from(bytes[1]))
   };
   let (width, height) = if image.starts_with(b"\x89PNG") {
      (short(16)? << 16 | short(18)?, short(20)? << 16 | short(22)?)
   } else if image.starts_with(&[0xFF, 0xD8]) {
      let mut at = 2;
      loop {
         // Each segment is its marker, its length and that many bytes. The
         // frame's, SOF0 to SOF15 but for three others there, holds the size.
         let marker = short(at)?;
         if marker >> 8 != 0xFF {
            return None;
         }
         if matches!(marker, 0xFFC0..=0xFFCF) && !matches!(marker, 0xFFC4 | 0xFFC8 | 0xFFCC) {
            break (short(at + 7)?, short(at + 5)?);
         }
         at += 2 + usize::try_from(short(at + 2)?).ok()?;
      }
   } else {
      return None;
   };
   (width > 0 && height > 0).then_some(Size { width, height })
}

/// A page's `<meta>` tags by name, with what each holds.
struct Tags(Vec<(String, String)>);

impl Tags {
   fn of(page: &str) -> Self {
      let mut tags = Vec::new();
      let mut rest = page;
      while let Some(at) = rest.find("<meta") {
         let (attributes, after) = attributes(&rest[at + "<meta".len()..]);
         rest = after;
         let find = |wanted: &[&str]| {
            attributes
               .iter()
               .find(|(name, _)| wanted.contains(&name.as_str()))
               .map(|(_, value)| value.clone())
         };
         if let (Some(name), Some(content)) = (find(&["property", "name"]), find(&["content"])) {
            tags.push((name, content));
         }
      }
      Self(tags)
   }

   /// The first tag called `name` that isn't blank.
   fn get(&self, name: &str) -> Option<&str> {
      self
         .0
         .iter()
         .find(|(known, content)| known == name && !content.trim().is_empty())
         .map(|(_, content)| content.as_str())
   }
}

/// The attributes up to the tag's end, and what follows it. A quoted `>` stays
/// in its value.
fn attributes(tag: &str) -> (Vec<(String, String)>, &str) {
   let mut found = Vec::new();
   let mut rest = tag;
   loop {
      rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
      if rest.is_empty() {
         return (found, rest);
      }
      if let Some(after) = rest.strip_prefix('>') {
         return (found, after);
      }
      let end = rest
         .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>'))
         .unwrap_or(rest.len());
      let name = rest[..end].to_ascii_lowercase();
      rest = rest[end..].trim_start();
      let Some(value) = rest.strip_prefix('=') else {
         continue;
      };
      let value = value.trim_start();
      let (value, after) = match value.chars().next() {
         Some(quote @ ('"' | '\'')) => {
            let value = &value[1..];
            value.split_once(quote).unwrap_or((value, ""))
         },
         _ => {
            let end = value
               .find(|c: char| c.is_whitespace() || c == '>')
               .unwrap_or(value.len());
            value.split_at(end)
         },
      };
      found.push((name, unescape(value)));
      rest = after;
   }
}

/// The longest entity read, `&#x10FFFF;`, so a run of `&` is gone through once.
const ENTITY: usize = 10;

fn unescape(text: &str) -> String {
   let mut out = String::with_capacity(text.len());
   let mut rest = text;
   while let Some(at) = rest.find('&') {
      out.push_str(&rest[..at]);
      rest = &rest[at..];
      let end = rest.bytes().take(ENTITY).position(|byte| byte == b';');
      let known = end.and_then(|end| {
         let letter = match &rest[1..end] {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => ' ',
            code => {
               let code = code.strip_prefix('#')?;
               let number = match code.strip_prefix(['x', 'X']) {
                  Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                  None => code.parse().ok()?,
               };
               char::from_u32(number)?
            },
         };
         Some((letter, end + 1))
      });
      let (letter, taken) = known.unwrap_or(('&', 1));
      out.push(letter);
      rest = &rest[taken..];
   }
   out.push_str(rest);
   out
}
