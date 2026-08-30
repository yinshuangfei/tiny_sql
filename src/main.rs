use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use tiny_sql::engine::Engine;
use tiny_sql::server::serve_forever;

fn print_usage() {
    eprintln!(
        "tiny-sql — a small MySQL-compatible SQL server\n\
         \n\
         Usage: tiny-sql [options]\n\
           --host HOST       bind address (default 127.0.0.1)\n\
           --port PORT       listen port (default 3307)\n\
           --data DIR        catalog directory (default ./data)\n\
           --memory          do not persist to disk\n\
           -v, --verbose     log connections and queries\n\
           -h, --help        show this help"
    );
}

fn main() {
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 3307;
    let mut data = PathBuf::from("data");
    let mut memory = false;
    let mut verbose = false;

    let args: Vec<String> = env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--host" => {
                i += 1;
                host = args.get(i).cloned().unwrap_or_else(|| {
                    eprintln!("--host requires an argument");
                    std::process::exit(2);
                });
            }
            "--port" => {
                i += 1;
                port = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| {
                        eprintln!("--port requires a number");
                        std::process::exit(2);
                    });
            }
            "--data" => {
                i += 1;
                data = PathBuf::from(args.get(i).cloned().unwrap_or_else(|| {
                    eprintln!("--data requires an argument");
                    std::process::exit(2);
                }));
            }
            "--memory" => memory = true,
            "-v" | "--verbose" => verbose = true,
            "-h" | "--help" => {
                print_usage();
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_usage();
                std::process::exit(2);
            }
        }
        i += 1;
    }

    if verbose {
        env::set_var("TINY_SQL_VERBOSE", "1");
    }

    let data_dir = if memory { None } else { Some(data) };
    let engine = Arc::new(Engine::new(data_dir, port));
    if let Err(e) = serve_forever(&host, port, engine, verbose) {
        eprintln!("server error: {e}");
        std::process::exit(1);
    }
}
