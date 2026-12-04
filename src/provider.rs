use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::embed::Embedded;
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::translation;

use crate::{NAMESPACE, SluggableApi, SluggableError, SluggableManager, redirect};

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
}
