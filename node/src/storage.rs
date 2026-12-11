use anyhow::{bail, ensure, Context, Result};
use orvethium_core::{Block, Chain, Transaction};
use rusqlite::{params, Connection, OpenFlags};
use std::path::Path;
use tokio::sync::{mpsc, oneshot};

pub struct Ledger {
    pub chain: Chain,
    db: Connection,
}

impl Ledger {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE;
            CREATE TABLE IF NOT EXISTS blocks(seq INTEGER PRIMARY KEY, hash TEXT NOT NULL UNIQUE, body BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS metadata(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            COMMIT;")?;
        let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        ensure!(integrity == "ok", "chain database integrity check failed");
        let mut chain = Chain::new();
        let genesis = chain.tip().id();
        let network = "orvethium-testnet-v1";
        let mut expected_tip = genesis.clone();
        {
            let tx = db.unchecked_transaction()?;
            let stored_blocks: usize =
                tx.query_row("SELECT COUNT(*) FROM blocks", [], |r| r.get(0))?;
            let meta_entries: usize =
                tx.query_row("SELECT COUNT(*) FROM metadata", [], |r| r.get(0))?;
            if meta_entries == 0 && stored_blocks == 0 {
                tx.execute("INSERT INTO metadata VALUES ('network',?1),('genesis',?2),('tip',?2),('count','0')", params![network, genesis])?;
            } else {
                let get = |key: &str| {
                    tx.query_row("SELECT value FROM metadata WHERE key=?1", [key], |r| {
                        r.get::<_, String>(0)
                    })
                };
                ensure!(
                    get("network")? == network && get("genesis")? == genesis,
                    "database network mismatch"
                );
                ensure!(
                    get("count")?.parse::<usize>()? == stored_blocks,
                    "missing block records"
                );
                expected_tip = get("tip")?;
            }
            tx.commit()?;
        }
        {
            let mut stmt = db.prepare("SELECT hash,body FROM blocks ORDER BY seq")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let hash: String = row.get(0)?;
                let bytes: Vec<u8> = row.get(1)?;
                let block: Block =
                    serde_json::from_slice(&bytes).context("invalid stored block encoding")?;
                ensure!(block.id() == hash, "stored block identifier mismatch");
                chain
                    .add_block(block)
                    .context("invalid block in chain database")?;
            }
        }
        ensure!(
            chain.tip().id() == expected_tip,
            "stored chain tip mismatch"
        );
        Ok(Self { chain, db })
    }

    pub fn accept_block(&mut self, block: Block) -> Result<String> {
        let hash = block.id();
        if let Some(existing) = self.chain.get(&hash) {
            ensure!(
                existing == &block,
                "conflicting body for known block header"
            );
            return Ok(hash);
        }
        let bytes = serde_json::to_vec(&block)?;
        let mut staged = self.chain.clone();
        staged.add_block(block)?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO blocks(hash,body) VALUES (?1,?2)",
            params![hash, bytes],
        )?;
        tx.execute(
            "UPDATE metadata SET value=?1 WHERE key='tip'",
            [staged.tip().id()],
        )?;
        tx.execute(
            "UPDATE metadata SET value=CAST(value AS INTEGER)+1 WHERE key='count'",
            [],
        )?;
        tx.commit()?;
        self.chain = staged;
        Ok(hash)
    }

    pub fn submit(&mut self, tx: Transaction) -> Result<String> {
        self.chain.submit(tx)
    }
}

// The same OS thread validates live and replayed blocks to reuse one RandomX cache.
type Job = Box<dyn FnOnce(&mut Ledger) + Send>;

#[derive(Clone)]
pub struct Service(mpsc::Sender<Job>);

impl Service {
    pub fn start(path: std::path::PathBuf) -> Result<Self> {
        let (sender, mut recv) = mpsc::channel::<Job>(64);
        let (ready, startup) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("ledger".into())
            .spawn(move || match Ledger::open(&path) {
                Ok(mut ledger) => {
                    if ready.send(Ok(())).is_ok() {
                        while let Some(job) = recv.blocking_recv() {
                            job(&mut ledger);
                        }
                    }
                }
                Err(e) => {
                    let _ = ready.send(Err(e));
                }
            })?;
        startup.recv()??;
        Ok(Self(sender))
    }

    pub async fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Ledger) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (sender, response) = oneshot::channel();
        if self
            .0
            .try_send(Box::new(move |ledger| {
                let _ = sender.send(f(ledger));
            }))
            .is_err()
        {
            bail!("ledger busy or unavailable");
        }
        response.await.context("ledger stopped")?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_second_writer_cannot_open_the_same_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chain.sqlite");
        let _first = Ledger::open(&path).unwrap();
        assert!(Ledger::open(&path).is_err());
    }

    #[test]
    fn failed_disk_commit_keeps_tip_and_utxos_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chain.sqlite");
        let mut ledger = Ledger::open(&path).unwrap();
        let blocks: Vec<Block> =
            serde_json::from_str(include_str!("../../tests/fixtures/three-node-blocks.json"))
                .unwrap();
        let first = &blocks[0];
        let genesis = ledger.chain.tip().id();
        ledger.db.execute_batch("CREATE TRIGGER fail_insert BEFORE INSERT ON blocks BEGIN SELECT RAISE(ABORT, 'test write failure'); END;").unwrap();
        assert!(ledger.accept_block(first.clone()).is_err());
        assert_eq!(ledger.chain.tip().id(), genesis);
        assert_eq!(ledger.chain.supply(), 0);
        assert!(ledger.chain.utxos(&first.miner).is_empty());
        ledger.db.execute_batch("DROP TRIGGER fail_insert").unwrap();
        assert_eq!(ledger.accept_block(first.clone()).unwrap(), first.id());
        let mut mismatched = first.clone();
        mismatched.reward += 1;
        assert!(ledger.accept_block(mismatched).is_err());
        drop(ledger);
        assert_eq!(Ledger::open(&path).unwrap().chain.tip().id(), first.id());
    }

    #[test]
    fn refuses_incomplete_or_corrupt_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chain.sqlite");
        drop(Ledger::open(&path).unwrap());
        let db = Connection::open(&path).unwrap();
        db.execute("UPDATE metadata SET value='incorrect' WHERE key='tip'", [])
            .unwrap();
        drop(db);
        assert!(Ledger::open(&path).is_err());
        std::fs::write(&path, b"invalid sqlite header").unwrap();
        assert!(Ledger::open(&path).is_err());
    }
}
