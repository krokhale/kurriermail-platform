//! Async hosted object I/O; native SQLite keeps its existing synchronous port.
use anyhow::{Result, anyhow};
use std::{future::Future, pin::Pin, sync::Arc};

pub type ObjectFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
// The caller and every uncancellable blocking task share one capacity lease.
pub type ObjectLease = Arc<tokio::sync::OwnedSemaphorePermit>;
pub trait ObjectStore: Send + Sync {
    fn load<'a>(&'a self, hash: &'a str, lease: ObjectLease) -> ObjectFuture<'a, Option<Vec<u8>>>;
    fn put<'a>(&'a self, hash: &'a str, bytes: Vec<u8>, lease: ObjectLease)
    -> ObjectFuture<'a, ()>;
}

pub struct BlockingObjects(pub Arc<dyn crate::blob::BlobStorage>);
impl ObjectStore for BlockingObjects {
    fn load<'a>(&'a self, hash: &'a str, lease: ObjectLease) -> ObjectFuture<'a, Option<Vec<u8>>> {
        let inner = self.0.clone();
        let hash = hash.to_owned();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let _lease = lease;
                crate::blob::validate(&hash, None)?;
                let value = inner.load(&hash)?;
                if let Some(bytes) = &value {
                    crate::blob::validate(&hash, Some(bytes))?;
                }
                Ok(value)
            })
            .await
            .map_err(|_| anyhow!("object task failed"))?
        })
    }
    fn put<'a>(
        &'a self,
        hash: &'a str,
        bytes: Vec<u8>,
        lease: ObjectLease,
    ) -> ObjectFuture<'a, ()> {
        let inner = self.0.clone();
        let hash = hash.to_owned();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let _lease = lease;
                crate::blob::validate(&hash, Some(&bytes))?;
                inner.put(&hash, &bytes)
            })
            .await
            .map_err(|_| anyhow!("object task failed"))?
        })
    }
}
