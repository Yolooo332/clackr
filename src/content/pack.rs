//! Named texts: some come with the app, the rest are the user's own files.

use crate::config;
use std::borrow::Cow;

pub struct Pack {
    /// What one is called in messages.
    pub what: &'static str,
    /// Where the user's own are, and how they end.
    pub folder: &'static str,
    pub ext: &'static str,
    pub bundled: &'static [(&'static str, &'static str)],
}

/// The bundled files of a folder in `data`, with their names.
macro_rules! bundled {
    ($folder:literal, $ext:literal, [$($name:literal),+ $(,)?]) => {
        &[$((
            $name,
            include_str!(concat!("../../data/", $folder, "/", $name, ".", $ext)),
        )),+]
    };
}

pub(crate) use bundled;

impl Pack {
    /// Bundled first.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.bundled.iter().map(|(n, _)| n.to_string()).collect();
        v.extend(config::user_files(self.folder, self.ext));
        v
    }

    pub fn bundled(&self, name: &str) -> Option<&'static str> {
        self.bundled.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
    }

    pub fn get(&self, name: &str) -> Result<Cow<'static, str>, String> {
        self.bundled(name)
            .map(Cow::Borrowed)
            .or_else(|| config::user_file(self.folder, name, self.ext).map(Cow::Owned))
            .ok_or_else(|| format!("no {} `{name}`", self.what))
    }
}
