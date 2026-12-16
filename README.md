<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/sluggable-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=sluggable-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/sluggable-for-rust-laravel/main/art/hero.png" alt="Sluggable for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/sluggable-for-rust-laravel"><img src="https://img.shields.io/crates/v/sluggable-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/sluggable-for-rust-laravel"><img src="https://img.shields.io/docsrs/sluggable-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/sluggable-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/sluggable-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/sluggable-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/sluggable-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=sluggable-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Sluggable for Rust Laravel

Single- and multi-language slugs for Laravel Rust models: string slug columns and JSON locale-map
columns, scoped per-locale uniqueness backed by engine-native unique indexes, route resolution,
validation rules and an optional slug history with 301 redirects. Slugs match the PHP
`sluggable-for-laravel` byte for byte, so a Rust and a PHP service can share one table.

## Installation

Requires Rust 1.99 and Laravel Rust 0.3.

```bash
cargo add sluggable-for-rust-laravel
```

The crate's `sqlite`, `postgres` and `mysql` features are for its standalone builds, tests and
docs.rs only: your app's own `laravel-rust` driver feature (`database-postgres`, `database-mysql`
or `database-sqlite`) completes the build.

## Usage

Register the provider and the model, describe its slug, and call the hooks:

```rust
// src/app.rs
use laravel::Application;
use laravel::model::{Changes, Draft, Hooks, create, model};
use sluggable_for_rust_laravel::{
    SlugDefinition, SlugOptions, Sluggable, SluggableServiceProvider, SoftDeletable, observe,
};

#[model(hooks)]
pub struct Post {
    pub id: i64,
    pub title: String,
    #[default]
    pub slug: String,
}

impl Sluggable for Post {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Post::slug).from(Post::title)])
    }
}

impl SoftDeletable for Post {} // or `const DELETED_AT`: trashed rows don't resolve

impl Hooks for Post {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

pub fn app() -> Application {
    Application::configure()
        .with_providers(|providers| {
            providers.add(SluggableServiceProvider);
        })
        .with_events(|events, _| observe::<Post>(events))
        .create()
}

pub async fn slugs() -> laravel::Result<()> {
    let post = create!(Post { title: "Žltý kôň", .. }).await?;
    assert_eq!(post.slug, "zlty-kon");
    let again = create!(Post { title: "Žltý kôň", .. }).await?;
    assert_eq!(again.slug, "zlty-kon-2");
    let found = Post::find_by_slug("zlty-kon-2").await?;
    assert_eq!(found.map(|post| post.id), Some(again.id));
    Ok(())
}
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/sluggable-for-rust-laravel](https://roundly-consulting.com/open-source/docs/sluggable-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=sluggable-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=sluggable-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=sluggable-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
