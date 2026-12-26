use anyhow::{Context, Result, ensure};
use chrono::{Days, NaiveDate, Timelike};
use clap::{Parser, Subcommand};
use munshi::{
    ai::{Access, Ai},
    backtest::{self, Rule},
    closing,
    config::{self, Config},
    digest,
    email::{self, Account},
    kite::{Kite, KiteError},
    ledger::Ledger,
    news, paths,
    prices::{self, Prices},
    progress, report, review, schedule, secrets, swing,
    telegram::{self, Bot, Owner},
    universe::Universe,
    weekly::{self, Messenger},
};
use std::{
    fs::File,
    time::{Duration, Instant},
};

/// Stock agent for Zerodha Kite. Practice mode: it cannot place real orders.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create your private settings file
    Init,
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
    /// Send this week's practice purchase to Telegram and wait for your answer
    Propose,
    /// Set up and check Claude, which explains reports and chooses news
    #[command(subcommand)]
    Ai(AiCmd),
    /// The daily market email
    #[command(subcommand)]
    Email(EmailCmd),
    /// Practise swing trades with simulated money
    #[command(subcommand)]
    Swing(SwingCmd),
    /// Stop new proposals
    Pause,
    /// Allow proposals again after a pause or /stop
    Resume,
    /// Show facts about the shares you own
    Review,
    /// Show how your shares have grown, next to the index ETF
    Progress,
    /// Manage your daily budget
    #[command(subcommand)]
    Budget(BudgetCmd),
    /// Manage saved past prices
    #[command(subcommand)]
    Prices(PricesCmd),
    /// Test a rule on past prices against an index ETF
    Backtest {
        #[arg(long, value_enum, default_value_t = Rule::Swing)]
        rule: Rule,
        /// Use the years kept aside for one honest check. Run it once
        #[arg(long = "final")]
        final_test: bool,
        /// Total budget to test, in rupees, instead of the one in your settings
        #[arg(long, value_parser = clap::value_parser!(u32).range(1_000..))]
        total: Option<u32>,
    },
    /// Link your Telegram bot
    #[command(subcommand)]
    Telegram(TelegramCmd),
    /// Run the reminder and summary automatically on weekdays
    #[command(subcommand)]
    Schedule(ScheduleCmd),
}

#[derive(Subcommand)]
enum AiCmd {
    /// Save a Claude API key in Keychain. Only needed for "key" in your settings
    Key,
    /// Send a tiny test request each way you have chosen
    Check,
}

#[derive(Subcommand)]
enum EmailCmd {
    /// Save your email account in Keychain and send a test email
    Setup,
    /// Print today's email without sending it
    Preview,
    /// Send today's email, once a day
    Send {
        /// Send it even if today's was already sent
        #[arg(long)]
        again: bool,
    },
}

#[derive(Subcommand)]
enum SwingCmd {
    /// Update practice trades, and send at most one idea to Telegram
    Run,
    /// Show the market direction, open trades and results
    Status,
    /// Allow new trades again after a full stop, once you have reviewed it
    Resume,
}

#[derive(Subcommand)]
enum BudgetCmd {
    /// Start counting from today. This cannot be reset
    Start,
}

#[derive(Subcommand)]
enum PricesCmd {
    /// Download daily prices since 2014. Safe to stop and run again
    Download,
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
    if let Cmd::Init = cli.command {
        return init();
    }
    let loaded = Config::load().and_then(|c| Ok((c.kite_bin()?, c)));
    if let Err(e) = &loaded
        && matches!(
            cli.command,
            Cmd::Summary { send: true }
                | Cmd::Remind
                | Cmd::Propose
                | Cmd::Swing(SwingCmd::Run)
                | Cmd::Email(EmailCmd::Send { .. })
        )
    {
        // A scheduled run must never fail silently.
        notify(&format!("Munshi settings problem: {e:#}"))?;
    }
    let (kite_bin, config) = loaded?;
    let kite = Kite::new(kite_bin, Duration::from_secs(60));
    match cli.command {
        Cmd::Init => unreachable!("handled above"),
        Cmd::Check => check(&kite, &config),
        Cmd::Summary { send } => {
            if send {
                read_inbox();
            }
            summary(&kite, &config, send)
        }
        Cmd::Ai(AiCmd::Key) => save_ai_key(&config),
        Cmd::Ai(AiCmd::Check) => check_ai(&config),
        Cmd::Email(EmailCmd::Setup) => email_setup(),
        Cmd::Email(EmailCmd::Preview) => {
            let mail = daily_email(&kite, &config)?;
            println!("{}", mail.text);
            match email_account()? {
                Some(_) => println!("\nNot sent. Your email account is ready."),
                None => println!("\nNot sent. Email is not set up."),
            }
            Ok(())
        }
        Cmd::Email(EmailCmd::Send { again }) => send_email(&kite, &config, again),
        Cmd::Propose => answerable("Weekly plan", &|l, owner| {
            weekly::run(&kite, l, owner, &config, &report::now_ist)
        }),
        Cmd::Swing(SwingCmd::Run) => answerable("Swing practice", &|l, owner| {
            swing::run(&kite, l, owner, &config, &report::now_ist)
        }),
        Cmd::Swing(SwingCmd::Status) => {
            let ledger = ledger()?;
            println!(
                "{}",
                swing::status(&ledger, &config, Some(&kite))?.unwrap_or_else(|| {
                    "Swing practice is off, because long_term_percent is 100.".into()
                })
            );
            println!("{}", swing::history(&ledger)?);
            Ok(())
        }
        Cmd::Swing(SwingCmd::Resume) => {
            ledger()?.resume_swing()?;
            println!("New swing trades are allowed. Losses are counted from here.");
            Ok(())
        }
        Cmd::Pause => {
            ledger()?.set_paused(true)?;
            println!("Paused. Run `munshi resume` to restart.");
            Ok(())
        }
        Cmd::Resume => {
            // Clears an old /stop first, so it cannot pause Munshi again later.
            read_inbox();
            ledger()?.set_paused(false)?;
            println!("Your weekly plan can start again.");
            Ok(())
        }
        Cmd::Review => {
            println!("{}", review::run(&kite, last_finished_day())?);
            Ok(())
        }
        Cmd::Progress => {
            println!(
                "{}",
                progress::run(&kite, &mut ledger()?, report::now_ist())?
            );
            Ok(())
        }
        Cmd::Remind => match kite.check_session().inspect(|()| read_inbox()) {
            Ok(()) => Ok(()),
            Err(KiteError::NotLoggedIn) => notify(report::LOGIN_MESSAGE),
            Err(e) => {
                notify(&format!("Kite check failed: {e}"))?;
                Err(e.into())
            }
        },
        Cmd::Budget(BudgetCmd::Start) => {
            let rules = config
                .budget
                .context("no [budget] in your settings; run `munshi init` and edit the file")?;
            let today = report::now_ist().date_naive();
            ledger()?.start(today)?;
            println!(
                "Budget starts {today}. It adds {} per trading day, up to {}.",
                report::rupees(rules.daily.into()),
                report::rupees(rules.total.into())
            );
            Ok(())
        }
        Cmd::Prices(PricesCmd::Download) => {
            prices::download(&kite, &mut open_prices()?, last_finished_day())
        }
        Cmd::Backtest {
            rule,
            final_test,
            total,
        } => run_backtest(&config, rule, final_test, total),
        Cmd::Telegram(TelegramCmd::Setup) => telegram_setup(),
        Cmd::Schedule(ScheduleCmd::Install) => {
            linked_bot()?;
            schedule::install()
        }
        Cmd::Schedule(ScheduleCmd::Remove) => schedule::remove(),
    }
}

/// Today's prices are final only after the market closes.
fn last_finished_day() -> NaiveDate {
    let now = report::now_ist();
    let today = now.date_naive();
    if now.hour() >= 18 {
        today
    } else {
        today - Days::new(1)
    }
}

/// Only one run at a time may read Telegram. Unlocks when dropped.
fn inbox_lock() -> Result<Option<File>> {
    let file = File::create(paths::data_dir()?.join("inbox.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Picks up a /stop sent while Munshi was not running. Problems are printed,
/// not returned, so they never prevent a summary or reminder.
fn read_inbox() {
    let read = || -> Result<()> {
        let owner = linked_bot()?;
        // If another run holds the lock, it is already reading.
        match inbox_lock()? {
            Some(_lock) => weekly::check_inbox(&ledger()?, &owner),
            None => Ok(()),
        }
    };
    if let Err(e) = read() {
        eprintln!("could not read Telegram: {e:#}");
    }
}

/// Runs a job that may wait for your answer on Telegram, and reports failures
/// there. If the Mac wakes late, several jobs start together, so each waits
/// for the one before it.
fn answerable(name: &str, job: &dyn Fn(&mut Ledger, &Owner) -> Result<String>) -> Result<()> {
    let owner = linked_bot()?;
    let started = Instant::now();
    let _lock = loop {
        match inbox_lock()? {
            Some(lock) => break lock,
            None if started.elapsed() > Duration::from_secs(45 * 60) => {
                anyhow::bail!("another run is still waiting for your answer")
            }
            None => std::thread::sleep(Duration::from_secs(5)),
        }
    };
    match ledger().and_then(|mut l| job(&mut l, &owner)) {
        Ok(text) => {
            println!("{text}");
            Ok(())
        }
        Err(e) => {
            owner.say(&match e.downcast_ref::<KiteError>() {
                Some(KiteError::NotLoggedIn) => {
                    format!("{name}: nothing was done today. {}", report::LOGIN_MESSAGE)
                }
                _ => format!("{name} failed: {e:#}"),
            })?;
            Err(e)
        }
    }
}

fn init() -> Result<()> {
    let path = config::path()?;
    ensure!(
        !path.exists(),
        "you already have settings at {}; edit that file",
        path.display()
    );
    config::create(&path)?;
    println!("Created {}", path.display());
    println!("The amounts in it are examples. Change them to yours:");
    println!("  open -e \"{}\"", path.display());
    Ok(())
}

fn ledger() -> Result<Ledger> {
    Ledger::open(&paths::data_dir()?.join("munshi.db"))
}

fn open_prices() -> Result<Prices> {
    Prices::open(&paths::data_dir()?.join("prices.db"))
}

fn run_backtest(config: &Config, rule: Rule, final_test: bool, total: Option<u32>) -> Result<()> {
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).expect("valid date");
    let (from, to) = if final_test {
        (day(2022, 1, 1), day(2026, 11, 30))
    } else {
        (day(2015, 1, 1), day(2021, 12, 31))
    };
    let rules = config.budget;
    let total = match (total, rules) {
        (Some(t), _) => i64::from(t),
        (None, Some(r)) => r.total,
        (None, None) => anyhow::bail!("add --total, or a [budget] in your settings"),
    };
    // With swing trading off, test the share it used to have.
    let swing_percent = match rules.map(|r| 100 - r.long_term_percent) {
        None | Some(0) => 30,
        Some(percent) => percent,
    };
    let store = open_prices()?;
    let start_percent = match rule {
        Rule::Swing | Rule::Dip | Rule::Trend => swing_percent,
        Rule::Strongest => 100,
    };
    let result = backtest::compare(
        rule,
        &store.load()?,
        &Universe::nifty_100()?,
        prices::BENCHMARK,
        from,
        to,
        total as f64,
        (total * start_percent) as f64 / 100.0,
    )?;
    println!("{}", result.report(prices::BENCHMARK));
    if final_test {
        let runs = store.record_final_test(rule.name(), &format!("{:?}", result.verdict()))?;
        println!("\nFinal test number {runs} for this rule.");
        if runs > 1 {
            println!(
                "Only the first one is a fair check. Changing the rule and trying again is not."
            );
        }
    }
    Ok(())
}

fn check(kite: &Kite, config: &Config) -> Result<()> {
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
        match (config.budget, ledger()?.start_day()?) {
            (None, _) => "not set; optional, see `munshi init`".to_owned(),
            (Some(_), Some(day)) => format!("started {day}"),
            (Some(_), None) => "not started; run `munshi budget start`".to_owned(),
        }
    );
    println!(
        "ETF:      {}",
        config
            .etf()
            .unwrap_or("not set; add your own choice to your settings")
    );
    session.map_err(Into::into)
}

fn summary(kite: &Kite, config: &Config, send: bool) -> Result<()> {
    let result = ledger().and_then(|mut l| report::daily(kite, &mut l, config, report::now_ist()));
    match result {
        Ok(text) => {
            println!("{text}");
            if send {
                notify(&text)?;
                monthly_report(kite, config)
            } else {
                Ok(())
            }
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

/// Saves the day's holdings, and sends the wealth report once a month.
fn monthly_report(kite: &Kite, config: &Config) -> Result<()> {
    let now = report::now_ist();
    let send = || -> Result<()> {
        let mut ledger = ledger()?;
        if let Some(text) = progress::monthly(kite, &mut ledger, now)? {
            notify(&text)?;
            progress::mark_sent(&ledger, now)?;
            // An extra. Without it, the report above is still complete.
            let explain = || match claude(config)? {
                Some(ai) => progress::explain(&ledger, config, &ai),
                None => Ok(None),
            };
            match explain() {
                Ok(Some(text)) => notify(&text)?,
                Ok(None) => {}
                Err(e) => eprintln!("no explanation: {e:#}"),
            }
        }
        Ok(())
    };
    send().or_else(|e| {
        notify(&format!("The wealth report could not be updated: {e:#}"))?;
        Err(e)
    })
}

/// Claude as chosen in the settings, or `None` when AI is off.
fn claude(config: &Config) -> Result<Option<Ai>> {
    let order = config.ai_order().to_vec();
    if order.is_empty() {
        return Ok(None);
    }
    let key = if order.contains(&Access::Key) {
        secrets::get(secrets::AI_KEY)?
    } else {
        None
    };
    Ok(Some(Ai {
        bin: config.claude_bin()?,
        order,
        key,
        timeout: Duration::from_secs(180),
    }))
}

fn test_ai(ai: &Ai, access: Access) -> Result<()> {
    let schema = serde_json::json!({
        "type": "object", "additionalProperties": false, "required": ["ready"],
        "properties": {"ready": {"type": "boolean"}}
    });
    ai.ask_with(
        access,
        "Reply that you are ready.",
        "Are you ready?",
        &schema,
    )
    .map(|_| ())
}

fn check_ai(config: &Config) -> Result<()> {
    let Some(ai) = claude(config)? else {
        println!("AI is off. Choose \"subscription\" or \"key\" under [ai] in your settings.");
        return Ok(());
    };
    for (n, &access) in ai.order.iter().enumerate() {
        let result = match test_ai(&ai, access) {
            Ok(()) => "works".to_owned(),
            Err(e) => format!("does not work: {e:#}"),
        };
        println!("{}. {access:?}: {result}", n + 1);
    }
    Ok(())
}

fn save_ai_key(config: &Config) -> Result<()> {
    println!("Create a key at https://platform.claude.com. Its use is billed to that account.");
    let key = rpassword::prompt_password("Claude API key (hidden): ")?;
    let key = key.trim().to_owned();
    ensure!(
        key.starts_with("sk-ant-") && key.chars().all(|c| c.is_ascii_graphic()),
        "that does not look like a Claude API key"
    );
    let ai = Ai {
        bin: config.claude_bin()?,
        order: vec![Access::Key],
        key: Some(key.clone()),
        timeout: Duration::from_secs(60),
    };
    test_ai(&ai, Access::Key).context("the key was not saved")?;
    secrets::set(secrets::AI_KEY, &key)?;
    println!("The key works and is saved in Keychain.");
    if !config.ai_order().contains(&Access::Key) {
        println!("To use it, add \"key\" to `use` under [ai] in your settings.");
    }
    Ok(())
}

/// The text of the private `.env` file in the settings folder, if there is one.
fn email_env() -> Result<Option<String>> {
    use std::os::unix::fs::PermissionsExt;
    let path = paths::data_dir()?.join(".env");
    let info = match std::fs::metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        info => info.with_context(|| format!("cannot read {}", path.display()))?,
    };
    ensure!(
        info.permissions().mode() & 0o077 == 0,
        "other accounts can read your app password; run: chmod 600 \"{}\"",
        path.display()
    );
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    Ok(Some(text))
}

/// The `.env` file comes first. Without one, the account is in Keychain.
fn email_account() -> Result<Option<Account>> {
    if let Some(text) = email_env()? {
        return Account::from_env(&text)
            .context("check the .env file in Munshi's settings folder")
            .map(Some);
    }
    secrets::get(secrets::EMAIL)?
        .map(|s| serde_json::from_str(&s).context("the saved email account is not valid"))
        .transpose()
}

fn ask_line(question: &str, default: &str) -> Result<String> {
    use std::io::Write;
    print!("{question} [{default}]: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let line = line.trim();
    Ok(if line.is_empty() { default } else { line }.to_owned())
}

fn email_setup() -> Result<()> {
    ensure!(
        email_env()?.is_none(),
        "your email account is in the .env file in Munshi's settings folder; change it there"
    );
    println!("Use an app password, not your normal password.");
    println!("For Gmail, create one at https://myaccount.google.com/apppasswords");
    let from = ask_line("Send from (email address)", "")?;
    email::address(&from)?;
    let to = ask_line("Send to", &from)?;
    email::address(&to)?;
    let server = ask_line("Mail server", "smtp.gmail.com")?;
    let port = ask_line("Port, 465 or 587", "465")?;
    ensure!(
        ["465", "587"].contains(&port.as_str()),
        "use port 465 or 587"
    );
    let password = rpassword::prompt_password("App password (hidden): ")?;
    let account = Account {
        from,
        to,
        server,
        port: port.parse()?,
        password: email::clean_password(&password),
    };
    let text = "Your daily market email is set up.";
    account
        .send("Munshi test email", text, &format!("<p>{text}</p>"))
        .context("nothing was saved")?;
    secrets::set(secrets::EMAIL, &serde_json::to_string(&account)?)?;
    println!("Saved in Keychain. Check your inbox, and the spam folder, for a test email.");
    Ok(())
}

fn daily_email(kite: &Kite, config: &Config) -> Result<digest::Email> {
    let now = report::now_ist();
    let day = digest::report_day(now);
    let figures = digest::figures(kite, day).or_else(|e| {
        let reason = match e {
            KiteError::NotLoggedIn => "Kite was not logged in today.".to_owned(),
            e => format!("Kite did not answer correctly ({e})."),
        };
        closing::official(day).map_err(|e| {
            eprintln!("NSE: {e:#}");
            format!("{reason} NSE's closing file could not be read either.")
        })
    });
    let gold = closing::gold(day).map_err(|e| {
        eprintln!("Gold: {e:#}");
        "IBJA's page could not be read.".to_owned()
    });
    let news = news::sections(now);
    ensure!(
        figures.is_ok() || gold.is_ok() || news.iter().any(|n| !n.stories.is_empty()),
        "no prices and no news could be read"
    );
    // A problem with Claude's settings must not stop the email.
    let ai = claude(config).unwrap_or_else(|e| {
        eprintln!("AI: {e:#}");
        None
    });
    Ok(digest::write(&figures, &gold, &news, ai.as_ref(), day))
}

fn send_email(kite: &Kite, config: &Config, again: bool) -> Result<()> {
    const SENT: &str = "email_sent";
    let day = digest::report_day(report::now_ist()).to_string();
    let send = || -> Result<()> {
        if let Some(text) = email_env()?
            && !email::env_switch(&text, "SEND_DAILY_EMAIL")?
        {
            println!("The daily email is off: SEND_DAILY_EMAIL is false.");
            return Ok(());
        }
        let Some(account) = email_account()? else {
            println!("Email is not set up. Run: munshi email setup");
            return Ok(());
        };
        let ledger = ledger()?;
        if !again && ledger.note(SENT)?.as_ref() == Some(&day) {
            println!("The email for {day} was already sent.");
            return Ok(());
        }
        let mail = daily_email(kite, config)?;
        account.send(&mail.subject, &mail.text, &mail.html)?;
        ledger.set_note(SENT, &day)?;
        println!("Sent: {}", mail.subject);
        Ok(())
    };
    send().or_else(|e| {
        notify(&format!("The daily market email failed: {e:#}"))?;
        Err(e)
    })
}

fn linked_bot() -> Result<Owner> {
    const HELP: &str = "not linked; run `munshi telegram setup`";
    let token = secrets::get(secrets::TELEGRAM_TOKEN)?.context(HELP)?;
    let chat = secrets::get(secrets::TELEGRAM_CHAT)?.context(HELP)?;
    let chat = chat.parse().context("the saved Telegram chat is invalid")?;
    Ok(Owner {
        bot: Bot::new(telegram::API, &token),
        id: chat,
    })
}

fn notify(text: &str) -> Result<()> {
    linked_bot()?.say(text)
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
        "Munshi is linked. It is in practice mode and cannot place real orders.",
    )?;
    secrets::set(secrets::TELEGRAM_TOKEN, token)?;
    secrets::set(secrets::TELEGRAM_CHAT, &chat.to_string())?;
    println!("Linked. Check Telegram for a confirmation.");
    Ok(())
}
