mod post;
mod preview;

use std::{
   cell::{
      Cell,
      RefCell,
   },
   collections::HashMap,
   ops::Range,
};

use exports::sunbird::plugin::messages_handler;
use post::Post;
use preview::{
   Page,
   Preview,
};
use sunbird::plugin::{
   discord::{
      Interceptor,
      Method,
      Request,
      Response,
      Route,
   },
   discord_write::intercept_responses,
   entities::Body,
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      defer,
      now,
      sleep,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   messages::{
      SendHook,
      hook_send,
   },
   rewrite::enqueue,
   types::Place,
};
use sunbird_sdk::{
   Api,
   Event,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "twitter",
      title = "X / Twitter",
      description = "Rewrite x.com and twitter.com links",
      default = true
   )]
   twitter:                 bool,
   #[setting(
      key = "twitterDomain",
      title = "X / Twitter mirror",
      description = "Preset replacement domain",
      default = TwitterMirror::Fixupx
   )]
   twitter_domain:          TwitterMirror,
   #[setting(
      key = "customTwitterDomain",
      title = "Custom X / Twitter domain",
      description = "Overrides preset when non-empty (e.g. goyimx.com)",
      default = ""
   )]
   custom_twitter_domain:   String,
   #[setting(
      key = "instagram",
      title = "Instagram",
      description = "Rewrite instagram.com links",
      default = true
   )]
   instagram:               bool,
   #[setting(
      key = "instagramDomain",
      title = "Instagram mirror",
      description = "Preset replacement domain",
      default = InstagramMirror::Kkinstagram
   )]
   instagram_domain:        InstagramMirror,
   #[setting(
      key = "customInstagramDomain",
      title = "Custom Instagram domain",
      description = "Overrides preset when non-empty",
      default = ""
   )]
   custom_instagram_domain: String,
   #[setting(
      key = "tiktok",
      title = "TikTok",
      description = "Rewrite tiktok.com links",
      default = true
   )]
   tiktok:                  bool,
   #[setting(
      key = "tiktokDomain",
      title = "TikTok mirror",
      description = "Preset replacement domain",
      default = TiktokMirror::Tnktok
   )]
   tiktok_domain:           TiktokMirror,
   #[setting(
      key = "customTiktokDomain",
      title = "Custom TikTok domain",
      description = "Overrides preset when non-empty",
      default = ""
   )]
   custom_tiktok_domain:    String,
   #[setting(
      key = "customRules",
      title = "Custom domain rewrites",
      description = "Comma-separated from=to pairs (e.g. reddit.com=rxddit.com, bsky.app=bskx.app)",
      default = ""
   )]
   custom_rules:            String,
   #[setting(
      key = "received",
      title = "Fix links you receive",
      description = "Show a preview from the mirror for other people's links when Discord has \
                     none. Your device then loads each link from the mirror or the site, so they \
                     and where they keep their media see your IP address",
      default = false
   )]
   received:                bool,
}

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum TwitterMirror {
   #[choice(value = "fixupx.com", label = "fixupx.com")]
   Fixupx,
   #[choice(value = "goyimx.com", label = "goyimx.com")]
   Goyimx,
   #[choice(value = "fxtwitter.com", label = "fxtwitter.com")]
   Fxtwitter,
   #[choice(value = "vxtwitter.com", label = "vxtwitter.com")]
   VxTwitter,
   #[choice(value = "custom", label = "custom")]
   Custom,
}

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum InstagramMirror {
   #[choice(value = "kkinstagram.com", label = "kkinstagram.com")]
   Kkinstagram,
   #[choice(value = "kirkstagram.com", label = "kirkstagram.com")]
   Kirkstagram,
   #[choice(value = "eeinstagram.com", label = "eeinstagram.com")]
   Eeinstagram,
   #[choice(value = "vxinstagram.com", label = "vxinstagram.com")]
   Vxinstagram,
   #[choice(value = "instagramez.com", label = "instagramez.com")]
   Instagramez,
   #[choice(value = "custom", label = "custom")]
   Custom,
}

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum TiktokMirror {
   #[choice(value = "tnktok.com", label = "tnktok.com")]
   Tnktok,
   #[choice(value = "vxtiktok.com", label = "vxtiktok.com")]
   Vxtiktok,
   #[choice(value = "tfxktok.com", label = "tfxktok.com")]
   Tfxktok,
   #[choice(value = "custom", label = "custom")]
   Custom,
}

const TWITTER_FALLBACK: &str = "fixupx.com";
const INSTAGRAM_FALLBACK: &str = "kkinstagram.com";
const TIKTOK_FALLBACK: &str = "tnktok.com";

fn clean_host(value: &str) -> String {
   let trimmed = value.trim();
   let lower = trimmed.to_ascii_lowercase();
   let start = if lower.starts_with("https://") {
      8
   } else if lower.starts_with("http://") {
      7
   } else {
      0
   };
   let rest = &trimmed[start..];
   let cut = rest.find('/').unwrap_or(rest.len());
   rest[..cut].to_owned()
}

struct Host<'a>(&'a str);

impl Host<'_> {
   fn lower(&self) -> String {
      self.0.to_ascii_lowercase()
   }

   fn bare(&self) -> String {
      let lower = self.lower();
      lower
         .strip_prefix("www.")
         .or_else(|| lower.strip_prefix("m."))
         .or_else(|| lower.strip_prefix("mobile."))
         .unwrap_or(&lower)
         .to_owned()
   }

   fn strip_prefixes(&self, prefixes: &[&str]) -> Option<(String, String)> {
      let lower = self.lower();
      for prefix in prefixes {
         if let Some(rest) = lower.strip_prefix(prefix) {
            return Some((rest.to_owned(), (*prefix).to_owned()));
         }
      }
      None
   }

   fn twitter(&self) -> bool {
      let lower = self.lower();
      let bare = lower
         .strip_prefix("www.")
         .or_else(|| lower.strip_prefix("mobile."))
         .unwrap_or(&lower);
      matches!(bare, "twitter.com" | "x.com")
   }

   fn instagram(&self) -> bool {
      let lower = self.lower();
      let bare = lower
         .strip_prefix("www.")
         .or_else(|| lower.strip_prefix("m."))
         .unwrap_or(&lower);
      bare == "instagram.com"
   }

   fn tiktok_prefix(&self) -> Option<String> {
      self
         .strip_prefixes(&["www.", "m.", "vm.", "vt.", ""])
         .filter(|(rest, _)| rest == "tiktok.com")
         .map(|(_, prefix)| prefix)
   }
}

fn pick_domain(custom: &str, preset: &str, fallback: &str) -> String {
   let cleaned = clean_host(custom);
   if !cleaned.is_empty() {
      return cleaned;
   }
   if preset == "custom" {
      fallback.to_owned()
   } else {
      preset.to_owned()
   }
}

struct Rules(Vec<(String, String)>);

impl Rules {
   fn parse(raw: &str) -> Self {
      let mut rules = Vec::new();
      for part in raw.split(',') {
         let Some((from, to)) = part.split_once('=') else {
            continue;
         };
         let from = clean_host(from).to_ascii_lowercase();
         let to = clean_host(to);
         if !from.is_empty() && !to.is_empty() {
            rules.push((from, to));
         }
      }
      Self(rules)
   }

   fn rewrite(&self, host: &Host) -> Option<String> {
      let lower = host.lower();
      let bare = host.bare();
      for (from, to) in &self.0 {
         if lower == *from || bare == *from {
            return Some(to.clone());
         }
      }
      None
   }
}

fn rewrite_host(host: &Host, options: &Options, rules: &Rules) -> Option<String> {
   if options.twitter && host.twitter() {
      return Some(pick_domain(
         &options.custom_twitter_domain,
         options.twitter_domain.as_str(),
         TWITTER_FALLBACK,
      ));
   }
   if options.instagram && host.instagram() {
      return Some(pick_domain(
         &options.custom_instagram_domain,
         options.instagram_domain.as_str(),
         INSTAGRAM_FALLBACK,
      ));
   }
   if options.tiktok
      && let Some(prefix) = host.tiktok_prefix()
   {
      let target = pick_domain(
         &options.custom_tiktok_domain,
         options.tiktok_domain.as_str(),
         TIKTOK_FALLBACK,
      );
      return Some(format!("{prefix}{target}"));
   }
   rules.rewrite(host)
}

fn fix_text(text: &str, options: &Options) -> Option<String> {
   let rules = Rules::parse(&options.custom_rules);
   let mut out = String::with_capacity(text.len());
   let mut rest = text;
   let mut changed = false;
   loop {
      let lower = rest.to_ascii_lowercase();
      let start = [lower.find("http://"), lower.find("https://")]
         .into_iter()
         .flatten()
         .min();
      let Some(start) = start else {
         out.push_str(rest);
         return if changed { Some(out) } else { None };
      };
      out.push_str(&rest[..start]);
      let bytes = rest.as_bytes();
      let mut at = start;
      while at < bytes.len() {
         let byte = bytes[at];
         if byte.is_ascii_whitespace() || matches!(byte, b'<' | b'>' | b'(' | b')') {
            break;
         }
         at += 1;
      }
      let url = &rest[start..at];
      let new_url = mirrored(url, options, &rules).unwrap_or_else(|| url.to_owned());
      if new_url != url {
         changed = true;
      }
      out.push_str(&new_url);
      rest = &rest[at..];
   }
}

/// `url` on the mirror set for its site. `None` too for one with a name or
/// password before its host, which leads elsewhere than it seems.
fn mirrored(url: &str, options: &Options, rules: &Rules) -> Option<String> {
   let scheme_end = url.find("://").unwrap_or(0) + 3;
   let after = &url[scheme_end..];
   let authority = &after[..after.find(['/', '?', '#', '\\']).unwrap_or(after.len())];
   if authority.contains('@') {
      return None;
   }
   let host = authority.split(':').next().unwrap_or_default();
   let next = rewrite_host(&Host(host), options, rules)?;
   Some(format!(
      "{}{next}{}",
      &url[..scheme_end],
      &after[host.len()..]
   ))
}

/// The parts of `text` in a spoiler or code. A mark nothing closes is text.
fn hidden(text: &str) -> Vec<Range<usize>> {
   let mut found = Vec::new();
   let mut at = 0;
   while let Some(next) = text[at..].find(['`', '|']) {
      let start = at + next;
      let before = &text[..start];
      if (start - before.trim_end_matches('\\').len()) % 2 == 1 {
         at = start + 1;
         continue;
      }
      let mark = &text[start..=start];
      let run = run_of(&text[start..], mark);
      let length = match (mark, run) {
         ("|", 1) => {
            at = start + 1;
            continue;
         },
         ("|", _) => 2,
         _ => run.min(3),
      };
      let inside = start + length;
      let end = if length == 3 || mark == "|" {
         text[inside..]
            .find(&mark.repeat(length))
            .map(|end| inside + end + length)
      } else {
         closing_run(text, inside, length)
      };
      if let Some(end) = end {
         found.push(start..end);
      }
      at = end.unwrap_or(start + run);
   }
   found
}

/// How many times `text` starts with `mark`.
fn run_of(text: &str, mark: &str) -> usize {
   (text.len() - text.trim_start_matches(mark).len()) / mark.len()
}

/// Where the first run of exactly `length` backticks from `at` on ends.
fn closing_run(text: &str, mut at: usize, length: usize) -> Option<usize> {
   loop {
      at += text[at..].find('`')?;
      let run = run_of(&text[at..], "`");
      at += run;
      if run == length {
         return Some(at);
      }
   }
}

/// The links in `text` Discord would preview: not in `<>`, a spoiler or code.
fn links(text: &str) -> Vec<&str> {
   let lower = text.to_ascii_lowercase();
   let hidden = hidden(text);
   let mut found = Vec::new();
   let mut at = 0;
   while let Some(next) = lower[at..].find("http") {
      let start = at + next;
      let rest = &text[start..];
      let end = rest
         .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '(' | ')' | '|' | '`' | '"'))
         .unwrap_or(rest.len());
      at = start + end.max("http".len());
      if !text[..start].ends_with('<') && !hidden.iter().any(|part| part.contains(&start)) {
         found.push(
            rest[..end].trim_end_matches(['.', ',', '!', '?', ';', ':', ']', '\'', '*', '~']),
         );
      }
   }
   found
}

/// A received link without a preview worth keeping.
struct Bare {
   link:  String,
   post:  Post,
   /// Where in the message's embeds Discord's own one is.
   embed: Option<usize>,
}

/// Previews asked for per message, so a wall of links doesn't flood a mirror.
const PER_MESSAGE: usize = 4;
/// Discord's `SUPPRESS_EMBEDS` message flag.
const SUPPRESS_EMBEDS: u64 = 1 << 2;

fn bare_links(message: &Value, options: &Options) -> Vec<Bare> {
   let flags = message.get("flags").and_then(|flags| flags.unsigned());
   let content = message.get("content").and_then(|content| content.text());
   let (0, Some(content)) = (flags.unwrap_or(0) & SUPPRESS_EMBEDS, content) else {
      return Vec::new();
   };
   let rules = Rules::parse(&options.custom_rules);
   let embeds = message
      .get("embeds")
      .map_or_else(Vec::new, |embeds| embeds.items());
   let text = |embed: &Value, key| embed.get(key).and_then(|text| text.text());
   let mut found = Vec::<Bare>::new();
   for link in links(&content) {
      if found.len() == PER_MESSAGE {
         break;
      }
      let Some(post) = Post::of(link, options, &rules) else {
         continue;
      };
      if found.iter().any(|known| post.same(&known.post)) {
         continue;
      }
      let embed = embeds
         .iter()
         .position(|embed| text(embed, "url").is_some_and(|url| post.is_at(&url, options, &rules)));
      let kept = embed.is_some_and(|at| {
         embeds[at].get("video").is_some()
            || text(&embeds[at], "description").is_some_and(|text| !text.is_empty())
      });
      if !kept {
         found.push(Bare {
            link: link.to_owned(),
            post,
            embed,
         });
      }
   }
   found
}

/// Puts each preview in `message`, over Discord's own embed of the link if it
/// has one. False when there were none, or `message` takes no changes.
fn put(message: &Value, previews: &[(Bare, Preview)]) -> bool {
   if previews.is_empty() {
      return false;
   }
   let mut embeds = message.get("embeds").map_or_else(Vec::new, |embeds| {
      embeds.items().iter().map(Value::to_text).collect()
   });
   for (bare, preview) in previews {
      let json = preview.json_for(&bare.link);
      match bare.embed {
         Some(at) => embeds[at] = json,
         None => embeds.push(json),
      }
   }
   message.set("embeds", &format!("[{}]", embeds.join(",")))
}

/// Posts remembered, so one seen again isn't asked about again.
const REMEMBERED: usize = 512;
/// How long, in milliseconds. Sites sign the addresses of their media, and
/// those run out.
const FRESH: u64 = 60 * 60 * 1000;

/// What asking about a post came to.
#[derive(Clone)]
enum Answer {
   Preview(Preview),
   /// Its pages say too little to draw.
   Nothing,
}

struct Remembered {
   answer: Answer,
   at:     u64,
}

fn remembered(post: &Post) -> Option<Answer> {
   ANSWERS.with_borrow(|answers| {
      let known = answers.get(&post.pages[0])?;
      (now().saturating_sub(known.at) < FRESH).then(|| known.answer.clone())
   })
}

/// Asks the pages of `post` until its preview is whole, for as long as `work`
/// is wanted.
async fn look_up(post: &Post, work: Work) -> Option<Preview> {
   match remembered(post) {
      Some(Answer::Preview(preview)) => return Some(preview),
      Some(Answer::Nothing) => return None,
      None => {},
   }
   let mut page = Page::default();
   let mut settled = true;
   for url in &post.pages {
      if page.complete() {
         break;
      }
      if !work.wanted() {
         return None;
      }
      if let Err(err) = page.ask(url, post).await {
         settled = false;
         let host = url.split('/').nth(2).unwrap_or_default();
         write(Level::Warn, &format!("fix-embeds: {host}: {err}"));
      }
   }
   if !work.wanted() {
      return None;
   }
   let preview = page.preview(&mut settled).await;
   // One a page failed to add to is asked about again next time.
   if settled {
      let answer = preview.clone().map_or(Answer::Nothing, Answer::Preview);
      ANSWERS.with_borrow_mut(|answers| {
         if answers.len() >= REMEMBERED {
            answers.clear();
         }
         answers.insert(post.pages[0].clone(), Remembered { answer, at: now() });
      });
   }
   preview
}

/// One go at a message's previews. A newer version of the message, its
/// deletion or the setting going off ends it.
#[derive(Clone, Copy)]
struct Work {
   id:   u64,
   turn: u64,
}

struct Working {
   turn:    u64,
   /// The message as JSON, for an update that names only what changed.
   message: String,
}

impl Work {
   /// Starts on `message`, over any older work on it.
   fn start(id: u64, message: &Value) -> Self {
      // Never the same twice, so work left over from before can't pass for new.
      let turn = TURN.get() + 1;
      TURN.set(turn);
      let message = message.to_text();
      WORKING.with_borrow_mut(|working| working.insert(id, Working { turn, message }));
      Self { id, turn }
   }

   fn wanted(self) -> bool {
      WORKING.with_borrow(|working| {
         working
            .get(&self.id)
            .is_some_and(|working| working.turn == self.turn)
      })
   }

   /// Ends it, and tells whether it was still wanted.
   fn finish(self) -> bool {
      let wanted = self.wanted();
      if wanted {
         drop_work(self.id);
      }
      wanted
   }
}

fn drop_work(id: u64) -> Option<Working> {
   WORKING.with_borrow_mut(|working| working.remove(&id))
}

/// `update` as a whole message: itself when it has the text, else what work
/// going on has of the message with it on top.
fn whole(update: &Value, older: Option<Working>) -> Option<Value> {
   if update.get("content").is_some() {
      return Value::parse(&update.to_text());
   }
   let message = Value::parse(&older?.message)?;
   for (key, value) in update.entries() {
      message.set(&key, &value.to_text());
   }
   Some(message)
}

/// When `message` was last edited. Discord's times sort as text.
fn edited(message: &Value) -> Option<String> {
   message.get("edited_timestamp")?.text()
}

/// Notes an edit the gateway told of.
fn note_edit(id: u64, message: &Value) {
   let Some(time) = edited(message) else {
      return;
   };
   EDITS.with_borrow_mut(|edits| {
      if edits.len() >= REMEMBERED {
         edits.clear();
      }
      edits.insert(id, time);
   });
}

/// Whether `message`, from history, is from before an edit already told of.
fn outdated(id: u64, message: &Value) -> bool {
   EDITS.with_borrow(|edits| {
      edits
         .get(&id)
         .is_some_and(|newest| edited(message).is_none_or(|time| time < *newest))
   })
}

/// Looks up the previews `message`, a writable copy, lacks and has Discord take
/// it with them, if `work` is wanted to the end.
async fn fix(message: Value, work: Work) {
   let mut previews = Vec::new();
   for bare in bare_links(&message, &Options::load()) {
      if let Some(preview) = look_up(&bare.post, work).await {
         previews.push((bare, preview));
      }
   }
   if work.finish()
      && put(&message, &previews)
      && let Err(err) = enqueue(Event::MessageUpdate.name(), &message.to_text())
   {
      write(Level::Warn, &format!("fix-embeds: {}", err.name()));
   }
}

/// Follows received messages while `on`.
fn receive(on: bool) -> Result<(), GatewayError> {
   if !on {
      RECEIVED.set(None);
      WAITING.take();
      WORKING.take();
      return Ok(());
   }
   let all = Filter {
      channel: None,
      guild:   None,
      author:  None,
   };
   RECEIVED.set(Some(Received {
      _messages: [
         subscribe(0, Event::MessageCreate.name(), all)?,
         subscribe(0, Event::MessageUpdate.name(), all)?,
         subscribe(0, Event::MessageDelete.name(), all)?,
         subscribe(0, Event::MessageDeleteBulk.name(), all)?,
      ],
      _history:  intercept_responses(0, &Route {
         method:   Some(Method::Get),
         endpoint: Api::Messages.into(),
      }),
   }));
   Ok(())
}

struct Received {
   _messages: [Subscription; 4],
   _history:  Interceptor,
}

struct Hooks {
   _send: SendHook,
}

thread_local! {
   static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
   static RECEIVED: RefCell<Option<Received>> = const { RefCell::new(None) };
   /// By the first page asked.
   static ANSWERS: RefCell<HashMap<String, Remembered>> = RefCell::new(HashMap::new());
   static TURN: Cell<u64> = const { Cell::new(0) };
   /// The work going on, by message.
   static WORKING: RefCell<HashMap<u64, Working>> = RefCell::new(HashMap::new());
   /// When messages were last edited, as the gateway told.
   static EDITS: RefCell<HashMap<u64, String>> = RefCell::new(HashMap::new());
   /// History waiting for previews, newest first.
   static WAITING: RefCell<Vec<(Value, Work)>> = const { RefCell::new(Vec::new()) };
}

struct FixEmbeds;

#[sunbird_sdk::plugin(settings: Options, grants: [messages, http, rewrite, discord_write], description: "Rewrites X/Twitter, Instagram, TikTok, and custom links for working embeds", version: "1.4.0", author: "cmdr-chara")]
impl Plugin for FixEmbeds {
   async fn init() -> Result<(), String> {
      HOOKS.set(Some(Hooks {
         _send: hook_send(0),
      }));
      receive(Options::load().received).map_err(|err| err.name().to_owned())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if key == OptionsKey::Received
         && let Err(err) = receive(options.received)
      {
         write(Level::Warn, &format!("fix-embeds: {}", err.name()));
      }
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let json = payload.json();
      let name = payload.event();
      if name == Event::MessageDeleteBulk.name() {
         let ids = json.get("ids").map_or_else(Vec::new, |ids| ids.items());
         for id in ids.iter().filter_map(Value::unsigned) {
            drop_work(id);
         }
         return;
      }
      let Some(id) = json.get("id").and_then(|id| id.unsigned()) else {
         return;
      };
      let older = drop_work(id);
      if name == Event::MessageDelete.name() {
         return;
      }
      note_edit(id, &json);
      if let Some(message) = whole(&json, older) {
         let work = Work::start(id, &message);
         fix(message, work).await;
      }
   }

   /// Previews already known go in before Discord reads the page. The others
   /// follow, so a slow mirror never holds history up.
   async fn discord_rewrite_response(
      _tag: u32,
      _request: Request,
      status: u16,
      body: &Body,
   ) -> Option<Response> {
      if status != 200 {
         return None;
      }
      let options = Options::load();
      let mut waiting = Vec::new();
      for message in body.messages() {
         let json = message.json();
         let mut previews = Vec::new();
         let mut unknown = false;
         for bare in bare_links(&json, &options) {
            match remembered(&bare.post) {
               Some(Answer::Preview(preview)) => previews.push((bare, preview)),
               Some(Answer::Nothing) => {},
               None => unknown = true,
            }
         }
         put(&json, &previews);
         if unknown
            && let Some(id) = message.id()
            && !outdated(id, &json)
            && let Some(copy) = Value::parse(&json.to_text())
         {
            let work = Work::start(id, &copy);
            waiting.push((copy, work));
         }
      }
      if !waiting.is_empty() {
         WAITING.with_borrow_mut(|queue| queue.extend(waiting));
         defer(0, 0);
      }
      None
   }

   async fn deferred(_tag: u32, _id: u64) {
      // Discord drops an update to a message it hasn't loaded yet.
      sleep(500).await;
      for (message, work) in WAITING.take() {
         if work.wanted() {
            fix(message, work).await;
         }
      }
   }

   fn send(_tag: u32, text: String, _place: Place) -> messages_handler::Verdict {
      if !text.to_ascii_lowercase().contains("http") {
         return messages_handler::Verdict::Keep;
      }
      let options = Options::load();
      match fix_text(&text, &options) {
         Some(fixed) => messages_handler::Verdict::Replace(fixed),
         None => messages_handler::Verdict::Keep,
      }
   }
}
