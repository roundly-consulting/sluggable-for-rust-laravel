use package_toolkit_for_rust_laravel::translation;

/// Everything that can go wrong while generating, checking or resolving a slug.
///
/// The messages match the PHP twin's exceptions, with the model's morph name where PHP prints its
/// class (no type path ever leaves the crate). `Locked` is translated (`sluggable::validation.locked`).
#[derive(Debug, thiserror::Error, laravel::errors::Status)]
pub enum SluggableError {
    /// A definition is invalid (`InvalidSlugDefinitionException`).
    #[error("{0}")]
    #[status(500)]
    InvalidDefinition(String),

    /// A locale is not a valid locale identifier.
    #[error("The locale [{0}] is not a valid locale identifier.")]
    #[status(500)]
    InvalidLocale(String),

    /// The bound [`SlugLocales`](crate::SlugLocales) refuses a locale-map slug in this locale
    /// (translatable's `strict_locales`, where the PHP twin's `setLocaleMap` throws).
    #[error(
        "The slug {} on [{model}] can't be written: the locale [{locale}] is not supported.",
        place(column, Some(locale))
    )]
    #[status(500)]
    UnsupportedLocale {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
        /// The refused locale.
        locale: String,
    },

    /// The affixes alone fill the slug's length.
    #[error(
        "The prefix, suffix and collision suffix of a slug take {fixed} of its {max_length} characters (maxLength), leaving no room for the slug itself."
    )]
    #[status(500)]
    NoRoomForBody {
        /// Characters the affixes and separators take.
        fixed: usize,
        /// The definition's `max_length`.
        max_length: usize,
    },

    /// A custom suffix generator returned something that isn't URL-safe.
    #[error("The custom collision suffix [{0}] is not URL-safe: use letters, numbers and the separator only.")]
    #[status(500)]
    InvalidSuffix(String),

    /// A custom slugger returned something that isn't a URL-safe slug.
    #[error("The custom slugger returned [{0}], which is not a URL-safe slug.")]
    #[status(500)]
    InvalidCustomOutput(String),

    /// Every probed candidate is taken.
    #[error("Could not find a free slug for {} on [{model}]; every probed candidate is taken.", place(column, locale.as_deref()))]
    #[status(500)]
    Exhausted {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
        /// The locale, for a locale map.
        locale: Option<String>,
    },

    /// The sources produced an empty slug and the definition fails on that.
    #[error("The sources of {} on [{model}] produced an empty slug.", place(column, locale.as_deref()))]
    #[status(500)]
    EmptySource {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
        /// The locale, for a locale map.
        locale: Option<String>,
    },

    /// A manual slug is not a safe URL segment.
    #[error(
        "The slug given for {} on [{model}] contains whitespace, a control character, \"/\", \"?\", \"#\" or \"%\", or is a \".\" / \"..\" dot segment.",
        place(column, locale.as_deref())
    )]
    #[status(500)]
    UnsafeValue {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
        /// The locale, for a locale map.
        locale: Option<String>,
    },

    /// A strict manual slug is longer than `max_length`.
    #[error(
        "The slug given for {} on [{model}] is {length} characters long; maxLength allows {max_length}.",
        place(column, locale.as_deref())
    )]
    #[status(500)]
    TooLong {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
        /// The locale, for a locale map.
        locale: Option<String>,
        /// The slug's length in characters.
        length: usize,
        /// The definition's `max_length`.
        max_length: usize,
    },

    /// A strict manual slug is already taken.
    #[error("The slug [{value}] for {} on [{model}] is already taken.", place(column, locale.as_deref()))]
    #[status(500)]
    AlreadyTaken {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
        /// The locale, for a locale map.
        locale: Option<String>,
        /// The slug.
        value: String,
    },

    /// The slug is locked and the write tried to change it.
    #[error("{}", locked_message(column, locale.as_deref(), model))]
    #[status(500)]
    Locked {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
        /// The locale, for a locale map.
        locale: Option<String>,
    },

    /// A write kept hitting the slug's unique index after every retry.
    #[error("The slug [{column}] on [{model}] kept colliding in the database after every retry.")]
    #[status(500)]
    RetriesExhausted {
        /// The model's morph name.
        model: String,
        /// The slug column.
        column: String,
    },

    /// The slug was found in the history: the model now lives at `current`. Rendered as a
    /// redirect (with `status`) for a GET or HEAD request whose path holds the old slug once, and
    /// as a 404 otherwise.
    #[error("The slug of [{model}] moved.")]
    #[status(404)]
    Moved {
        /// The model's morph name.
        model: String,
        /// The slug the request used.
        requested: String,
        /// The model's slug now.
        current: String,
        /// The redirect status (301, 302, 307 or 308).
        status: u16,
    },

    /// No model has the slug.
    #[error("No query results for model [{model}] {slug}")]
    #[status(404)]
    NotFound {
        /// The model's morph name.
        model: String,
        /// The slug looked up.
        slug: String,
    },

    /// The database driver has no slug index DDL.
    #[error("Slug index DDL is not supported on the [{0}] driver; create the unique index by hand.")]
    #[status(500)]
    UnsupportedDriver(String),

    /// The slug history can't store the model's key: it doesn't fit `SLUGGABLE_KEY_TYPE` (this
    /// build's [`history_key_type`](crate::history_key_type)).
    #[error(
        "[{0}] has a primary key that doesn't fit sluggable.key_type [{key_type}]; slug history cannot store its id.",
        key_type = crate::models::history_key_type()
    )]
    #[status(500)]
    UnsupportedKey(String),

    /// A database or framework error.
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

impl From<laravel::Error> for SluggableError {
    fn from(error: laravel::Error) -> Self {
        Self::Framework(error)
    }
}

impl SluggableError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidDefinition(message.into())
    }
}

fn place(column: &str, locale: Option<&str>) -> String {
    match locale {
        Some(locale) => format!("[{column}.{locale}]"),
        None => format!("[{column}]"),
    }
}

fn locked_message(column: &str, locale: Option<&str>, model: &str) -> String {
    let attribute = match locale {
        Some(locale) => format!("{column}.{locale}"),
        None => column.to_owned(),
    };
    translation::trans_with(
        &format!("{}::validation.locked", crate::NAMESPACE),
        &[("attribute", &attribute), ("model", model)],
    )
}
