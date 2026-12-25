use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use munshi::{
    kite::{Kite, KiteError},
    ledger::Ledger,
    paths, report, schedule, secrets,
    telegram::{self, Bot},
};
use std::time::Duration;

/// Read-only Kite monitor. It cannot place orders.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check the Kite login, Telegram link and budget
    Check,
    /// Show today's portfolio and budget
    Summary {
        /// Send it to Telegram as well
        #[arg(long)]
        send: bool,
    },
    /// Send a Telegram reminder if Kite needs a login
    Remind,
    /// Manage the ₹1,000 daily budget
    #[command(subcommand)]
    Budget(BudgetCmd),
    /// Link your Telegram bot
    #[command(subcommand)]
    Telegram(TelegramCmd),
    /// Run the reminder and summary automatically on weekdays
    #[command(subcommand)]
    Schedule(ScheduleCmd),
}

#[derive(Subcommand)]
enum BudgetCmd {
    /// Start counting from today. This cannot be reset
    Start,
}

#[derive(Subcommand)]
enum TelegramCmd {
    /// Save the bot token in Keychain and link your chat
    Setup,
}

#[derive(Subcommand)]
enum ScheduleCmd {
    Install,
    Remove,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let kite = Kite::new(paths::kite_bin()?, Duration::from_secs(60));
    match cli.command {
        Cmd::Check => check(&kite),
        Cmd::Summary { send } => summary(&kite, send),
        Cmd::Remind => match kite.check_session() {
            Ok(()) => Ok(()),
            Err(KiteError::NotLoggedIn) => notify(report::LOGIN_MESSAGE),
            Err(e) => {
                notify(&format!("Kite check failed: {e}"))?;
                Err(e.into())
            }
        },
        Cmd::Budget(BudgetCmd::Start) => {
            let today = report::now_ist().date_naive();
            ledger()?.start(today)?;
            println!("Budget starts {today}. It adds ₹1,000 per trading day, up to ₹50,000.");
            Ok(())
        }
        Cmd::Telegram(TelegramCmd::Setup) => telegram_setup(),
        Cmd::Schedule(ScheduleCmd::Install) => {
            linked_bot()?;
            schedule::install()
        }
        Cmd::Schedule(ScheduleCmd::Remove) => schedule::remove(),
    }
}

fn ledger() -> Result<Ledger> {
    Ledger::open(&paths::data_dir()?.join("munshi.db"))
}

fn check(kite: &Kite) -> Result<()> {
    let session = kite.check_session();
    println!(
        "Kite:     {}",
        match &session {
            Ok(()) => "logged in".to_owned(),
            Err(e) => e.to_string(),
        }
    );
    println!(
        "Telegram: {}",
        match linked_bot() {
            Ok(_) => "linked".to_owned(),
            Err(e) => e.to_string(),
        }
    );
    println!(
        "Budget:   {}",
        match ledger()?.start_day()? {
            Some(day) => format!("started {day}"),
            None => "not started; run `munshi budget start`".to_owned(),
        }
    );
    session.map_err(Into::into)
}

fn summary(kite: &Kite, send: bool) -> Result<()> {
    let result = ledger().and_then(|mut l| report::daily(kite, &mut l, report::now_ist()));
    match result {
        Ok(text) => {
            println!("{text}");
            if send { notify(&text) } else { Ok(()) }
        }
        Err(e) => {
            // A scheduled run must never fail silently.
            if send {
                notify(&match e.downcast_ref::<KiteError>() {
                    Some(KiteError::NotLoggedIn) => {
                        format!("No summary today. {}", report::LOGIN_MESSAGE)
                    }
                    _ => format!("Daily summary failed: {e:#}"),
                })?;
            }
            Err(e)
        }
    }
}

fn linked_bot() -> Result<(Bot, i64)> {
    const HELP: &str = "not linked; run `munshi telegram setup`";
    let token = secrets::get(secrets::TELEGRAM_TOKEN)?.context(HELP)?;
    let chat = secrets::get(secrets::TELEGRAM_CHAT)?.context(HELP)?;
    let chat = chat.parse().context("the saved Telegram chat is invalid")?;
    Ok((Bot::new(telegram::API, &token), chat))
}

fn notify(text: &str) -> Result<()> {
    let (bot, chat) = linked_bot()?;
    bot.send(chat, text)
}

fn telegram_setup() -> Result<()> {
    println!("In Telegram, message @BotFather, send /newbot and copy the token it gives you.");
    let token = rpassword::prompt_password("Bot token (hidden): ")?;
    let token = token.trim();
    ensure!(
        !token.is_empty()
            && token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c)),
        "that does not look like a bot token"
    );
    let bot = Bot::new(telegram::API, token);
    let name = bot.me()?.username;
    let code = telegram::link_code()?;
    println!("Open https://t.me/{name}, press Start and send this code: {code}");
    println!("Waiting up to 3 minutes...");
    let chat = bot.wait_for_code(&code, Duration::from_secs(180))?;
    bot.send(
        chat,
        "Munshi is linked. It is read-only and cannot place orders.",
    )?;
    secrets::set(secrets::TELEGRAM_TOKEN, token)?;
    secrets::set(secrets::TELEGRAM_CHAT, &chat.to_string())?;
    println!("Linked. Check Telegram for a confirmation.");
    Ok(())
}
