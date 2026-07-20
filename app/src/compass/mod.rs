mod model;
mod response;
mod runtime;

use warpui::AppContext;

pub(crate) use model::{CompassCatalogStatus, CompassSessionsEvent, CompassSessionsModel};
pub(crate) use response::CompassResponseStart;
pub(crate) use runtime::{agent_dir, CompassRuntimeStatus};

pub(crate) fn init(ctx: &mut AppContext) {
    ctx.add_singleton_model(CompassSessionsModel::new);
}
