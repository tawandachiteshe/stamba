use std::path::PathBuf;

use app::jobs::{EnsureSendingLimits, MailServerJob};
use app::mailserver::ConfigDir;
use app::mailserver::ops::MailOp;
use app::mailserver::senders;
use laravel::queue;
use laravel::testing::prelude::*;

fn config() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sending-limits")
}

fn app_with_config() -> Application {
    let _ = std::fs::remove_dir_all(config());
    std::fs::create_dir_all(config().join("rspamd/override.d")).unwrap();
    app::testing::configure()
        .with_env("MAILSERVER_CONFIG_DIR", config().display().to_string())
        .create()
}

#[laravel::test(app = app_with_config)]
async fn missing_mailbox_limits_are_put_in_place_once(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake().except::<EnsureSendingLimits>();
    EnsureSendingLimits.dispatch().await?;
    queue.assert_pushed_where::<MailServerJob>(|job| matches!(job.op, MailOp::SyncSenders { rules: None }));
    drop(queue);

    senders::write(&ConfigDir::new(config()), &[]).unwrap();
    let queue = queue::fake().except::<EnsureSendingLimits>();
    EnsureSendingLimits.dispatch().await?;
    queue.assert_not_pushed::<MailServerJob>();
    Ok(())
}
