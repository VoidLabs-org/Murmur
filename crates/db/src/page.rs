use uuid::Uuid;

/// Which part of a list to return. IDs sort by creation time, so they are the cursors.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    /// Only items older than this ID. Without `after`, the page ends right before it.
    pub before: Option<Uuid>,
    /// Only items newer than this ID. The page starts right after it.
    pub after: Option<Uuid>,
    pub limit: u32,
}
