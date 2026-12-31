# Single SQLite actor for both reads and writes

All `tappet.db` queries—including read-only Settings/Stats analytics rollups—route through the single-writer SQLite actor thread over an `mpsc` channel rather than maintaining a separate read connection pool. Because the database is strictly local and compact (indexed 365-day Input Bucket rollups finish in milliseconds), routing everything through one actor eliminates connection-pool and lock-contention complexity while keeping shutdown draining and WAL checkpointing trivial.
