//! The closed option sets of a slug definition, with the PHP twin's values.

use std::fmt;
use std::str::FromStr;

use enums_for_rust_laravel::Helpers;
use serde::{Deserialize, Serialize};

macro_rules! options {
    ($(#[$meta:meta])* $name:ident { $($(#[$variant_meta:meta])* $variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Helpers)]
        pub enum $name {
            $($(#[$variant_meta])* #[serde(rename = $value)] $variant),+
        }

        impl $name {
            /// The value the PHP twin stores and reads (`if_empty`).
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $value),+ }
            }

            /// Every value, in declaration order.
            pub const VALUES: &'static [&'static str] = &[$($value),+];
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                match value.trim() {
                    $($value => Ok(Self::$variant),)+
                    other => Err(format!("`{other}` is not one of: {}", Self::VALUES.join(", "))),
                }
            }
        }

        impl From<&str> for $name {
            /// Parses a compile-time default.
            ///
            /// # Panics
            ///
            /// When the value isn't one of the variants: a programmer error in a default.
            fn from(value: &str) -> Self {
                value.parse().unwrap_or_else(|error: String| panic!("{error}"))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }
    };
}

options! {
    /// Why a slug changed (`SlugChanged::reason`).
    ChangeReason {
        /// Generated for an empty slug.
        Generated = "generated",
        /// Regenerated over an existing slug.
        Regenerated = "regenerated",
        /// Given by hand.
        Manual = "manual",
        /// Regenerated after a unique-index collision.
        CollisionRetry = "collision_retry",
        /// Re-suffixed when a soft-deleted row came back to a taken slug.
        Restored = "restored",
    }
}

options! {
    /// What happens when the sources produce an empty slug.
    EmptySourcePolicy {
        /// Use a random slug.
        Random = "random",
        /// Leave the slug empty.
        Skip = "skip",
        /// Fail with [`crate::SluggableError::EmptySource`].
        Fail = "fail",
    }
}

options! {
    /// Which locales a locale-map slug resolves through.
    LocaleFallback {
        /// The current locale only.
        None = "none",
        /// The current locale, then the fallback locale.
        Fallback = "fallback",
        /// The current, fallback and every supported locale.
        Any = "any",
    }
}

options! {
    /// Whether one locale's slug may repeat another locale's.
    LocaleUniqueness {
        /// Unique within each locale.
        PerLocale = "per_locale",
        /// Unique across every locale.
        AcrossLocales = "across_locales",
    }
}

options! {
    /// What happens to a slug given by hand.
    ManualSlugPolicy {
        /// Slugged and made unique.
        Normalize = "normalize",
        /// Kept as given (if URL-safe), made unique.
        Verbatim = "verbatim",
        /// Kept as given; taken or too long fails.
        Strict = "strict",
    }
}

options! {
    /// Which slugs a regeneration rewrites.
    RegenerationMode {
        /// Only empty slugs.
        Missing = "missing",
        /// Slugs that no longer match their sources.
        Stale = "stale",
        /// Every slug.
        All = "all",
    }
}

options! {
    /// How a collision suffix is made.
    SuffixStrategy {
        /// `-2`, `-3`, …
        Sequential = "sequential",
        /// Random letters and digits.
        Random = "random",
        /// A custom generator.
        Custom = "custom",
    }
}

options! {
    /// Which locales a locale-map slug is generated for.
    TargetLocales {
        /// The locales the source has.
        Source = "source",
        /// Every supported locale.
        Supported = "supported",
        /// The current locale.
        Current = "current",
    }
}

options! {
    /// Where slugs must be unique.
    Uniqueness {
        /// Anywhere: duplicates allowed.
        None = "none",
        /// Across the table.
        Global = "global",
        /// Within scope columns or a scope closure.
        Scoped = "scoped",
    }
}

options! {
    /// When an update regenerates the slug.
    UpdatePolicy {
        /// Never.
        Never = "never",
        /// Only when the slug is empty.
        IfEmpty = "if_empty",
        /// When a source column changed.
        WhenSourceChanges = "when_source_changes",
        /// On every update.
        Always = "always",
    }
}

options! {
    /// The status of a history redirect.
    RedirectStatus {
        /// Moved permanently.
        MovedPermanently = "301",
        /// Found.
        Found = "302",
        /// Temporary redirect.
        Temporary = "307",
        /// Permanent redirect.
        Permanent = "308",
    }
}

impl RedirectStatus {
    /// The status code.
    pub fn code(self) -> u16 {
        self.as_str().parse().unwrap_or(301)
    }
}

options! {
    /// The key type of the history's model ids. It must be the type this build stores: `uuid`
    /// and `ulid` need the `uuid-keys` / `ulid-keys` feature.
    KeyType {
        /// Unsigned big integers.
        Bigint = "bigint",
        /// UUIDs (the `uuid-keys` feature).
        Uuid = "uuid",
        /// ULIDs (the `ulid-keys` feature).
        Ulid = "ulid",
    }
}
