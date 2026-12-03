//! Presentation language is separate from request, record and credential identities.
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language { Chinese, English }
impl Language {
    pub fn parse(value: &str) -> Option<Self> {
        match value { "zh" => Some(Self::Chinese), "en" => Some(Self::English), _ => None }
    }
    pub fn tag(self) -> &'static str {
        match self { Self::Chinese => "zh", Self::English => "en" }
    }
}
static READ_PREFERENCE: OnceLock<fn() -> Option<Language>> = OnceLock::new();
pub fn register_preference_reader(reader: fn() -> Option<Language>) {
    let _ = READ_PREFERENCE.set(reader);
}
pub fn current() -> Option<Language> { READ_PREFERENCE.get().and_then(|read| read()) }

#[derive(Deserialize)]
struct Message { zh: String, en: String }
pub fn message(language: Language, key: &str) -> &'static str {
    static CATALOG: OnceLock<BTreeMap<String, Message>> = OnceLock::new();
    let messages = CATALOG.get_or_init(|| serde_json::from_str(include_str!("../../../desktop/src/messages.json")).expect("built-in message catalog"));
    let row = &messages[key];
    match language { Language::Chinese => &row.zh, Language::English => &row.en }
}
pub fn browser_text(language: Option<Language>, key: &str) -> String {
    match language {
        Some(language) => message(language,key).to_owned(),
        None => format!("{}\n{}",message(Language::Chinese,key),message(Language::English,key))
    }
}
