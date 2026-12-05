use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::embed::Embedded;
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::translation;

use crate::{NAMESPACE, SluggableApi, SluggableConfig, SluggableError, SluggableManager, history_key_type, redirect};

static LANG: Embedded = laravel::embed!("resources/lang");

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers the package: its config, translations, migration, commands, API and the redirect
/// for moved slugs. Sluggable models register themselves with [`observe`](crate::observe).
#[derive(Debug, Clone, Copy, Default)]
pub struct SluggableServiceProvider;

impl ServiceProvider for SluggableServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        translation::register(NAMESPACE, &LANG);
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        app.instance_as(Arc::new(SluggableManager) as Arc<dyn SluggableApi>);
        app.errors()
            .render(|error: &SluggableError, request, _status| match error {
                SluggableError::Moved {
                    requested,
                    current,
                    status,
                    ..
                } => redirect::moved(request, requested, current, *status),
                _ => None,
            });
    }

    // The trait's method is async; checking the settings needs no await.
    #[allow(clippy::unused_async_trait_impl)]
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let key_type = app.config().section::<SluggableConfig>().key_type;
        if key_type.as_str() != history_key_type() {
            return Err(laravel::Error::new(
                500,
                ConfigError::invalid(
                    "SLUGGABLE_KEY_TYPE",
                    key_type.as_str(),
                    format!(
                        "expected {}, the type this build stores (enable the `uuid-keys` or `ulid-keys` feature for another)",
                        history_key_type()
                    ),
                ),
            ));
        }
        Ok(())
    }
}
