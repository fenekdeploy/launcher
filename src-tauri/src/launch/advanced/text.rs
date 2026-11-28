//! The confirmation's words in the launcher's language: the core shows it
//! itself, so its text never comes from the window.

pub struct Words {
    pub lang: &'static str,
    pub title: &'static str,
    pub pre_launch: &'static str,
    pub post_exit: &'static str,
    pub wrapper: &'static str,
    pub env: &'static str,
    pub run: &'static str,
    pub not_now: &'static str,
    /// A page could open the dialog itself: the player's own typing is the only reason
    /// to say yes.
    pub warning: &'static str,
}

impl Words {
    /// Formats the confirmation intro naming the installation.
    pub fn intro_for(&self, name: &str) -> String {
        crate::i18n::fmt(
            self.lang,
            "advancedLaunch.intro",
            &[("name", crate::i18n::Arg::Text(name))],
        )
    }
}

/// Resolves the confirmation dialog's words in the launcher's language.
pub fn for_language(language: &str) -> Words {
    Words {
        lang: crate::i18n::tag(language),
        title: crate::i18n::t(language, "advancedLaunch.title"),
        pre_launch: crate::i18n::t(language, "advancedLaunch.preLaunch"),
        post_exit: crate::i18n::t(language, "advancedLaunch.postExit"),
        wrapper: crate::i18n::t(language, "advancedLaunch.wrapper"),
        env: crate::i18n::t(language, "advancedLaunch.env"),
        run: crate::i18n::t(language, "advancedLaunch.run"),
        not_now: crate::i18n::t(language, "advancedLaunch.notNow"),
        warning: crate::i18n::t(language, "advancedLaunch.warning"),
    }
}
