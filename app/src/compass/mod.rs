mod model;
mod response;
mod runtime;

use warpui::AppContext;

pub(crate) use model::{CompassCatalogStatus, CompassSessionsEvent, CompassSessionsModel};
pub(crate) use response::CompassResponseStart;
pub(crate) use runtime::{agent_dir, CompassRuntimeStatus};

pub(crate) fn init(ctx: &mut AppContext) {
    let model = ctx.add_singleton_model(CompassSessionsModel::new);
    model.update(ctx, |model, ctx| {
        model.refresh_runtime_status(ctx);
        model.refresh_catalog(ctx);
        model.refresh_commands(ctx);
    });
}
