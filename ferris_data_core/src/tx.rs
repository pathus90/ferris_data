use crate::FerrisError;
use sqlx::{Database, Pool, Transaction};
use std::sync::Arc;
use tokio::sync::Mutex;

/// Shared handle to an active `sqlx::Transaction`, allowing multiple repositories
/// to execute operations atomically within the same transaction.
pub struct Tx<DB: Database> {
    inner: Arc<Mutex<Option<Transaction<'static, DB>>>>,
}

impl<DB: Database> Clone for Tx<DB> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<DB: Database> Tx<DB> {
    /// Starts a new database transaction on `pool`.
    pub async fn begin(pool: &Pool<DB>) -> Result<Self, FerrisError> {
        let tx = pool.begin().await?;
        Ok(Self {
            inner: Arc::new(Mutex::new(Some(tx))),
        })
    }

    /// Commits the underlying transaction.
    pub async fn commit(self) -> Result<(), FerrisError> {
        let tx = {
            let mut guard = self.inner.lock().await;
            guard.take().ok_or_else(|| {
                FerrisError::QueryParseError("transaction has already been closed".into())
            })?
        };
        tx.commit().await?;
        Ok(())
    }

    /// Rolls back the underlying transaction.
    pub async fn rollback(self) -> Result<(), FerrisError> {
        let tx = {
            let mut guard = self.inner.lock().await;
            guard.take().ok_or_else(|| {
                FerrisError::QueryParseError("transaction has already been closed".into())
            })?
        };
        tx.rollback().await?;
        Ok(())
    }

    #[doc(hidden)]
    pub fn inner(&self) -> &Arc<Mutex<Option<Transaction<'static, DB>>>> {
        &self.inner
    }
}

/// Execution target for a generated repository: either a connection pool or an active transaction.
pub enum DbExecutor<DB: Database> {
    Pool(Pool<DB>),
    Tx(Tx<DB>),
}

impl<DB: Database> Clone for DbExecutor<DB> {
    fn clone(&self) -> Self {
        match self {
            DbExecutor::Pool(p) => DbExecutor::Pool(p.clone()),
            DbExecutor::Tx(tx) => DbExecutor::Tx(tx.clone()),
        }
    }
}

impl<DB: Database> DbExecutor<DB> {
    /// Returns the underlying pool if this repository was created from a pool.
    pub fn pool(&self) -> Option<&Pool<DB>> {
        match self {
            DbExecutor::Pool(p) => Some(p),
            DbExecutor::Tx(_) => None,
        }
    }
}
