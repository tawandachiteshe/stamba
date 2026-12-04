use laravel::model::{create, model, update};
use laravel::time::Timestamp;

use crate::maillog::tail::Cursor;

/// How far the dashboard has read a mail-server log, so each run reads only what is new.
#[model]
pub struct LogCursor {
    pub id: u64,
    pub name: String,
    pub inode: i64,
    pub offset: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl LogCursor {
    pub async fn position(name: &str) -> laravel::Result<Option<Cursor>> {
        let Some(saved) = Self::query().filter(Self::name.eq(name)).first().await? else {
            return Ok(None);
        };
        Ok(Some(Cursor {
            inode: u64::try_from(saved.inode)?,
            offset: u64::try_from(saved.offset)?,
        }))
    }

    pub async fn save(name: &str, cursor: Cursor) -> laravel::Result<()> {
        let inode = i64::try_from(cursor.inode)?;
        let offset = i64::try_from(cursor.offset)?;
        match Self::query().filter(Self::name.eq(name)).first().await? {
            Some(mut saved) => {
                update!(saved { inode, offset }).await?;
            }
            None => {
                create!(LogCursor { name, inode, offset }).await?;
            }
        }
        Ok(())
    }
}
