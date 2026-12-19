//! The posts links lead to. Asking about one shows who answers the device's IP
//! address, so on known sites the address is built from the post's ids.

use crate::{
   Host,
   InstagramMirror,
   Options,
   Rules,
   clean_host,
   rewrite_host,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
   Twitter,
   Instagram,
   Tiktok,
   /// From the user's own rules.
   Custom,
}

pub struct Post {
   site:      Site,
   /// The same for every way to write a link to it.
   key:       String,
   /// The pages to ask, the mirror's first.
   pub pages: Vec<String>,
}

impl Post {
   pub fn of(link: &str, options: &Options, rules: &Rules) -> Option<Self> {
      let Parts { host, rest } = Parts::of(link)?;
      let known = Host(host);
      let mirror = rewrite_host(&known, options, rules)?;
      let path = rest.split('?').next().unwrap_or_default();
      let segments = path
         .split('/')
         .filter(|segment| !segment.is_empty())
         .collect::<Vec<_>>();
      // As `rewrite_host` does, a site switched off is left to the rules.
      if options.twitter && known.twitter() {
         let [user, "status" | "statuses", id, ..] = segments[..] else {
            return None;
         };
         return (name(user) && number(id)).then(|| {
            Self {
               site:  Site::Twitter,
               key:   format!("x/{id}"),
               pages: vec![format!("https://{mirror}/{user}/status/{id}")],
            }
         });
      }
      if options.instagram && known.instagram() {
         let (kind, code) = match segments[..] {
            [kind, code] | [_, kind, code] => (kind, code),
            _ => return None,
         };
         let kind = match kind {
            "p" | "tv" => kind,
            "reel" | "reels" => "reel",
            _ => return None,
         };
         // The other mirrors keep their tags for Discord's own crawler, or
         // send everyone else on to pages of their own.
         let custom = clean_host(&options.custom_instagram_domain);
         let mirror = if custom.is_empty() {
            InstagramMirror::Kirkstagram.as_str()
         } else {
            &custom
         };
         return name(code).then(|| {
            Self {
               site:  Site::Instagram,
               key:   format!("instagram/{code}"),
               pages: [mirror, "www.instagram.com"]
                  .map(|host| format!("https://{host}/{kind}/{code}/"))
                  .into(),
            }
         });
      }
      if options.tiktok && known.tiktok_prefix().is_some() {
         let (key, path) = match segments[..] {
            [user, kind @ ("video" | "photo"), id]
               if user.strip_prefix('@').is_some_and(name) && number(id) =>
            {
               (id, format!("{user}/{kind}/{id}"))
            },
            ["t", code] if name(code) => (code, format!("t/{code}")),
            [code] if name(code) && host.to_ascii_lowercase().starts_with('v') => {
               (code, code.to_owned())
            },
            _ => return None,
         };
         return Some(Self {
            site:  Site::Tiktok,
            key:   format!("tiktok/{key}"),
            pages: vec![format!("https://{mirror}/{path}")],
         });
      }
      (!segments.is_empty()).then(|| {
         Self {
            site:  Site::Custom,
            key:   format!("{}{rest}", known.bare()),
            pages: vec![format!("https://{mirror}{rest}")],
         }
      })
   }

   pub fn same(&self, other: &Self) -> bool {
      self.key == other.key
   }

   /// Whether `link` leads to it too.
   pub fn is_at(&self, link: &str, options: &Options, rules: &Rules) -> bool {
      Self::of(link, options, rules).is_some_and(|post| post.same(self))
   }

   /// `url`, from the page at `page`, when it is a picture or video that page
   /// or its site keeps. A post can't have the device ask anyone else. A page
   /// from the user's own rules is trusted with where it keeps them.
   pub fn media(&self, url: &str, page: &str) -> Option<String> {
      let from = Parts::of(page)?.host;
      let url = if url.starts_with('/') && !url.starts_with("//") {
         format!("https://{from}{url}")
      } else {
         url.to_owned()
      };
      if !url.starts_with("https://") {
         return None;
      }
      let host = Parts::of(&url)?.host.to_ascii_lowercase();
      let hosts: &[&str] = match self.site {
         Site::Twitter => &["twimg.com"],
         Site::Instagram => &["cdninstagram.com", "fbcdn.net"],
         Site::Tiktok => &["tiktokcdn.com", "tiktokcdn-us.com", "tiktokcdn-eu.com"],
         Site::Custom => &[],
      };
      let kept = self.site == Site::Custom
         || host == from.to_ascii_lowercase()
         || hosts.iter().any(|known| {
            host
               .strip_suffix(known)
               .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
         });
      kept.then_some(url)
   }
}

/// A web link's host, and its path and query.
struct Parts<'link> {
   host: &'link str,
   rest: &'link str,
}

impl<'link> Parts<'link> {
   /// `None` for a link with anything else before its path, like a port or the
   /// name and password in `https://x.com:a@example.com`, or with what some
   /// parsers read as another host.
   fn of(link: &'link str) -> Option<Self> {
      let (scheme, after) = link.split_once("://")?;
      if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
         || after.contains(|c: char| c == '\\' || c.is_control() || c.is_whitespace())
      {
         return None;
      }
      let after = after.split('#').next().unwrap_or_default();
      let (host, rest) = after.split_at(after.find(['/', '?']).unwrap_or(after.len()));
      let plain = !host.is_empty()
         && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'));
      plain.then_some(Self { host, rest })
   }
}

/// Whether `text` could be a user's name or a post's code.
fn name(text: &str) -> bool {
   !text.is_empty()
      && text.len() <= 64
      && text != "."
      && text != ".."
      && text
         .bytes()
         .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn number(text: &str) -> bool {
   !text.is_empty() && text.len() <= 20 && text.bytes().all(|byte| byte.is_ascii_digit())
}
