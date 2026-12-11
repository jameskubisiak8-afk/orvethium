use anyhow::{ensure, Result};
use clap::{Parser, Subcommand};
use orvethium_wallet::{vault, Node, DEFAULT_NODE};
use std::{
    io::{self, BufRead},
    path::PathBuf,
};
use zeroize::Zeroizing;

#[derive(Parser)]
#[command(version, about = "Orvethium experimental testnet wallet")]
struct Cli {
    #[arg(long, default_value = "orvethium.orvw")]
    file: PathBuf,
    #[arg(long, default_value=DEFAULT_NODE)]
    node: String,
    /// Read one passphrase line on stdin (for protected pipes).
    #[arg(long)]
    password_stdin: bool,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    Create,
    Address,
    Balance,
    /// Verify and copy the encrypted wallet to a new file.
    Backup {
        destination: PathBuf,
    },
    /// Verify a backup and restore it to the unused --file path.
    Restore {
        source: PathBuf,
    },
    Estimate {
        recipient: String,
        amount_orvm: String,
    },
    Send {
        recipient: String,
        amount_orvm: String,
        #[arg(long)]
        max_fee_veth: Option<u64>,
    },
}

fn main() -> Result<()> {
    let args = Cli::parse();
    let password = if args.password_stdin {
        let mut value = Zeroizing::new(String::new());
        io::stdin().lock().read_line(&mut value)?;
        while value.ends_with(['\r', '\n']) {
            value.pop();
        }
        value
    } else {
        let value = Zeroizing::new(rpassword::prompt_password("Wallet passphrase: ")?);
        if matches!(args.action, Action::Create) {
            let repeat = Zeroizing::new(rpassword::prompt_password("Repeat passphrase: ")?);
            ensure!(*value == *repeat, "passphrases do not match");
        }
        value
    };
    let p = password.as_bytes();
    match args.action {
        Action::Create => println!("{}", vault::create(&args.file, p)?),
        Action::Address => println!("{}", vault::address(&args.file, p)?),
        Action::Backup { destination } => {
            println!("{}", vault::copy_verified(&args.file, &destination, p)?)
        }
        Action::Restore { source } => println!("{}", vault::copy_verified(&source, &args.file, p)?),
        Action::Balance => println!(
            "{}",
            serde_json::to_string_pretty(
                &Node::new(&args.node)?.account(&vault::address(&args.file, p)?)?
            )?
        ),
        Action::Estimate {
            recipient,
            amount_orvm,
        } => println!(
            "{}",
            serde_json::to_string_pretty(&Node::new(&args.node)?.estimate(
                &vault::address(&args.file, p)?,
                &recipient,
                &amount_orvm
            )?)?
        ),
        Action::Send {
            recipient,
            amount_orvm,
            max_fee_veth,
        } => println!(
            "{}",
            Node::new(&args.node)?.send(&args.file, p, &recipient, &amount_orvm, max_fee_veth)?
        ),
    }
    Ok(())
}
