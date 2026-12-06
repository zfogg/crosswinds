use chrono::Utc;
use uuid::Uuid;

pub(crate) fn name(label: &str, extension: &str) -> String {
    let now = Utc::now();
    let timestamp = now.format("%Y-%m-%dT%H-%M-%S%.3fZ");
    let hash = Uuid::new_v4().simple();
    format!("crosswinds-{timestamp}-{hash}-{label}.{extension}")
}
