Intentionally empty. See .cargo/config.toml: the SQLCipher build script needs these
settings on Windows, but the app uses Rust crypto and never links OpenSSL.
