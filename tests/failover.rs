//! The breaker rules, the fallback share and the staging guard, over scripted transports.

mod common;

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use common::{message, recipient};
use mail::{
    Accepted, BreakerPolicy, Class, Clock, DeliveryLag, Failover, MailTransport, ManualClock,
    MemoryTransport, Message, Outage, Refusal, ScriptedTransport, StagingTransport, TransportError,
};
use tokio::sync::Notify;

type Scripted = Arc<ScriptedTransport>;
type Harness = (
    Failover<Scripted, Scripted, Arc<ManualClock>>,
    Scripted,
    Scripted,
    Arc<ManualClock>,
);

fn harness_with(policy: BreakerPolicy, share: u32) -> Harness {
    let primary = Arc::new(ScriptedTransport::new("primary"));
    let fallback = Arc::new(ScriptedTransport::new("fallback"));
    let clock = Arc::new(ManualClock::new(
        UNIX_EPOCH + Duration::from_secs(1_000_000),
    ));
    let failover =
        Failover::new(primary.clone(), fallback.clone(), policy, share).with_clock(clock.clone());
    (failover, primary, fallback, clock)
}

fn harness() -> Harness {
    harness_with(BreakerPolicy::RECOMMENDED, 10)
}

fn timeout() -> TransportError {
    TransportError::transient("connect timed out")
}

fn auth_failure() -> TransportError {
    TransportError::unavailable(Outage::Auth, "535 5.7.8 authentication credentials invalid")
}

fn minutes(count: u64) -> Duration {
    Duration::from_secs(count * 60)
}

/// The name of the provider that took a security mail.
async fn provider(failover: &impl MailTransport) -> String {
    failover
        .send(&message(Class::Security))
        .await
        .expect("accepted")
        .provider
}

#[tokio::test]
async fn security_mail_fails_over_and_keeps_its_message_id() {
    let (failover, primary, fallback, _) = harness();
    primary.push(Err(auth_failure()));
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(
        primary.calls()[0].message_id(),
        fallback.calls()[0].message_id()
    );
}

#[tokio::test]
async fn a_permanent_refusal_does_not_fail_over() {
    let (failover, primary, fallback, _) = harness();
    let refusal = TransportError::rejected(true, "550 5.1.1 user unknown");
    primary.push(Err(refusal.clone()));
    assert_eq!(failover.send(&message(Class::Security)).await, Err(refusal));
    assert_eq!(fallback.calls().len(), 0);
}

#[tokio::test]
async fn other_classes_are_held_while_the_breaker_is_open() {
    let (failover, primary, fallback, clock) = harness();
    primary.push(Err(auth_failure()));
    assert_eq!(provider(&failover).await, "fallback");
    clock.advance(minutes(1));
    for class in [Class::Transactional, Class::Notification] {
        assert_eq!(
            failover.send(&message(class)).await,
            Err(TransportError::Refused(Refusal::PrimaryDown {
                retry_after: minutes(29)
            }))
        );
    }
    assert_eq!(primary.calls().len(), 1);
    assert_eq!(fallback.calls().len(), 1);
}

#[tokio::test]
async fn other_classes_do_not_fail_over_when_the_primary_fails() {
    for class in [Class::Transactional, Class::Notification] {
        let (failover, primary, fallback, _) = harness();
        primary.push(Err(auth_failure()));
        assert_eq!(failover.send(&message(class)).await, Err(auth_failure()));
        assert_eq!(primary.calls().len(), 1);
        assert_eq!(fallback.calls().len(), 0);
    }
}

#[tokio::test]
async fn a_failed_probe_holds_for_the_longer_of_retry_after_and_the_open_time() {
    for (asked, held) in [(20, 20), (2, 10)] {
        let (failover, primary, _, clock) = harness();
        failover.report_outage(Outage::Down);
        clock.advance(minutes(10));
        primary.push(Err(TransportError::retry_after(
            minutes(asked),
            "429 slow down",
        )));
        assert_eq!(provider(&failover).await, "fallback");
        assert_eq!(
            failover.send(&message(Class::Transactional)).await,
            Err(TransportError::Refused(Refusal::PrimaryDown {
                retry_after: minutes(held)
            }))
        );
        assert_eq!(primary.calls().len(), 1);
    }
}

#[tokio::test]
async fn one_535_opens_the_breaker_for_30_minutes() {
    let (failover, primary, _, clock) = harness();
    primary.push(Err(auth_failure()));
    assert_eq!(provider(&failover).await, "fallback");
    clock.advance(minutes(29));
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(primary.calls().len(), 1);
    clock.advance(minutes(1));
    assert_eq!(provider(&failover).await, "primary");
}

#[tokio::test]
async fn two_timeouts_do_not_open_the_breaker_and_three_do() {
    let (failover, primary, fallback, _) = harness();
    for _ in 0..3 {
        primary.push(Err(timeout()));
    }
    for _ in 0..2 {
        assert_eq!(
            failover.send(&message(Class::Security)).await,
            Err(timeout())
        );
    }
    assert_eq!(fallback.calls().len(), 0);
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(primary.calls().len(), 3);
}

#[tokio::test]
async fn timeouts_count_only_in_a_row_and_within_five_minutes() {
    let (failover, primary, fallback, clock) = harness();
    for outcome in [
        Err(timeout()),
        Err(timeout()),
        Ok(()),
        Err(timeout()),
        Err(timeout()),
        Err(timeout()),
    ] {
        primary.push(outcome);
    }
    for _ in 0..5 {
        let _ = failover.send(&message(Class::Security)).await;
    }
    clock.advance(minutes(6));
    assert_eq!(
        failover.send(&message(Class::Security)).await,
        Err(timeout())
    );
    assert_eq!(fallback.calls().len(), 0);
}

#[tokio::test]
async fn a_recipient_refusal_never_opens_the_breaker() {
    let (failover, primary, fallback, _) = harness();
    for _ in 0..10 {
        primary.push(Err(TransportError::rejected(
            true,
            "550 5.1.1 user unknown",
        )));
    }
    for _ in 0..10 {
        let _ = failover.send(&message(Class::Security)).await;
    }
    assert_eq!(provider(&failover).await, "primary");
    assert_eq!(fallback.calls().len(), 0);
}

#[tokio::test]
async fn after_the_open_time_one_probe_decides() {
    let (failover, primary, _, clock) = harness();
    for _ in 0..4 {
        primary.push(Err(timeout()));
    }
    for _ in 0..3 {
        let _ = failover.send(&message(Class::Security)).await;
    }
    clock.advance(minutes(10));
    // The probe fails: open again for the full time, and the security mail still leaves.
    assert_eq!(provider(&failover).await, "fallback");
    clock.advance(minutes(9));
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(primary.calls().len(), 4);
    clock.advance(minutes(1));
    assert_eq!(provider(&failover).await, "primary");
    // The breaker is closed, not still half open: one error neither trips it nor reaches the fallback.
    primary.push(Err(timeout()));
    let sent = failover.send(&message(Class::Security)).await;
    assert_eq!(sent.map(drop), Err(timeout()));
}

#[tokio::test]
async fn retry_after_is_honoured() {
    let (failover, primary, _, clock) = harness();
    primary.push(Err(TransportError::retry_after(
        minutes(2),
        "429 slow down",
    )));
    assert_eq!(provider(&failover).await, "fallback");
    clock.advance(minutes(1));
    assert_eq!(provider(&failover).await, "fallback");
    clock.advance(minutes(1));
    assert_eq!(provider(&failover).await, "primary");
}

#[tokio::test]
async fn the_quota_at_95_percent_sends_security_mail_to_the_fallback() {
    let (failover, _, _, _) = harness();
    failover.report_quota(94, 100);
    assert_eq!(provider(&failover).await, "primary");
    failover.report_quota(95, 100);
    assert_eq!(provider(&failover).await, "fallback");
    assert!(failover.send(&message(Class::Transactional)).await.is_err());
    failover.report_quota(0, 100);
    assert_eq!(provider(&failover).await, "primary");
}

#[tokio::test]
async fn a_blocked_sending_domain_opens_without_a_send() {
    let (failover, primary, _, _) = harness();
    failover.report_outage(Outage::SenderBlocked);
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(primary.calls().len(), 0);
}

#[tokio::test]
async fn late_delivery_events_open_the_breaker() {
    let policy = BreakerPolicy {
        delivery_lag: Some(DeliveryLag::RECOMMENDED),
        ..BreakerPolicy::RECOMMENDED
    };
    let (failover, _, _, clock) = harness_with(policy, 10);
    assert_eq!(provider(&failover).await, "primary");
    clock.advance(minutes(10));
    // One late mail is not enough.
    assert_eq!(provider(&failover).await, "primary");
    clock.advance(minutes(10));
    assert_eq!(provider(&failover).await, "fallback");
}

#[tokio::test]
async fn delivered_mail_does_not_count_as_late() {
    let policy = BreakerPolicy {
        delivery_lag: Some(DeliveryLag::RECOMMENDED),
        ..BreakerPolicy::RECOMMENDED
    };
    let (failover, _, _, clock) = harness_with(policy, 10);
    let sent = message(Class::Security);
    for _ in 0..3 {
        assert_eq!(provider(&failover).await, "primary");
    }
    failover.report_delivered(sent.message_id());
    clock.advance(minutes(20));
    assert_eq!(provider(&failover).await, "primary");
}

#[tokio::test]
async fn the_fallback_share_stops_at_its_limit_until_the_next_day() {
    let (failover, _, fallback, clock) = harness_with(BreakerPolicy::RECOMMENDED, 2);
    failover.report_quota(1, 1);
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(
        failover.send(&message(Class::Security)).await,
        Err(TransportError::Refused(Refusal::FallbackShareSpent))
    );
    assert_eq!(fallback.calls().len(), 2);
    assert_eq!(failover.fallback_used_today(), 2);
    clock.advance(Duration::from_hours(24));
    assert_eq!(failover.fallback_used_today(), 0);
    assert_eq!(provider(&failover).await, "fallback");
    failover.seed_fallback_used(2);
    assert!(failover.send(&message(Class::Security)).await.is_err());
}

#[tokio::test]
async fn staging_refuses_an_address_off_the_allowlist() {
    let inner = Arc::new(MemoryTransport::new());
    let staging = StagingTransport::new(inner.clone(), [recipient("tester@mail.test")]);
    assert_eq!(
        staging.send(&message(Class::Security)).await,
        Err(TransportError::Refused(Refusal::NotAllowlisted))
    );
    assert_eq!(inner.sent().len(), 0);
}

#[tokio::test]
async fn staging_delivers_to_the_allowlist_with_a_prefix() {
    let inner = Arc::new(MemoryTransport::new());
    let staging = StagingTransport::new(inner.clone(), [recipient("Person@mail.test")]);
    staging
        .send(&message(Class::Security))
        .await
        .expect("allowlisted");
    assert_eq!(inner.sent()[0].subject(), "[staging] Subject");
}

struct GatedTransport {
    started: Notify,
    release: Notify,
    outcome: Result<(), TransportError>,
    calls: AtomicUsize,
}

impl GatedTransport {
    fn new(outcome: Result<(), TransportError>) -> Self {
        Self {
            started: Notify::new(),
            release: Notify::new(),
            outcome,
            calls: AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl MailTransport for GatedTransport {
    fn name(&self) -> &'static str {
        "primary"
    }

    async fn send(&self, _message: &Message) -> Result<Accepted, TransportError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            self.started.notify_one();
            self.release.notified().await;
        }
        self.outcome.clone().map(|()| Accepted {
            provider: self.name().to_owned(),
        })
    }
}

struct SteppableClock(Mutex<SystemTime>);

impl SteppableClock {
    fn new(start: SystemTime) -> Self {
        Self(Mutex::new(start))
    }

    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += by;
    }

    fn rewind(&self, by: Duration) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) -= by;
    }
}

impl Clock for SteppableClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[tokio::test]
async fn an_outage_reported_during_a_probe_is_not_lost() {
    let rejection = TransportError::rejected(true, "550 5.1.1 user unknown");
    for outcome in [Ok(()), Err(rejection)] {
        let primary = Arc::new(GatedTransport::new(outcome.clone()));
        let fallback = Arc::new(ScriptedTransport::new("fallback"));
        let clock = Arc::new(ManualClock::new(
            UNIX_EPOCH + Duration::from_secs(1_000_000),
        ));
        let policy = BreakerPolicy::RECOMMENDED;
        let failover = Failover::new(primary.clone(), fallback, policy, 10);
        let failover = failover.with_clock(clock.clone());
        failover.report_outage(Outage::Down);
        clock.advance(minutes(10));

        let probe = message(Class::Security);
        let outage = async {
            primary.started.notified().await;
            failover.report_outage(Outage::SenderBlocked);
            primary.release.notify_one();
        };
        let (probe_result, ()) = tokio::join!(failover.send(&probe), outage);
        match outcome {
            Ok(()) => assert_eq!(probe_result.expect("accepted").provider, "primary"),
            Err(expected) => assert_eq!(probe_result, Err(expected)),
        }

        assert_eq!(provider(&failover).await, "fallback");
        assert_eq!(primary.calls(), 1);
    }
}

#[tokio::test]
async fn a_second_send_during_a_probe_is_held() {
    let primary = Arc::new(GatedTransport::new(Ok(())));
    let fallback = Arc::new(ScriptedTransport::new("fallback"));
    let clock = Arc::new(ManualClock::new(
        UNIX_EPOCH + Duration::from_secs(1_000_000),
    ));
    let policy = BreakerPolicy::RECOMMENDED;
    let failover = Failover::new(primary.clone(), fallback, policy, 10);
    let failover = failover.with_clock(clock.clone());
    failover.report_outage(Outage::Down);
    clock.advance(minutes(10));

    let probe = message(Class::Security);
    let others = async {
        primary.started.notified().await;
        assert_eq!(provider(&failover).await, "fallback");
        assert_eq!(
            failover.send(&message(Class::Transactional)).await,
            Err(TransportError::Refused(Refusal::PrimaryDown {
                retry_after: Duration::from_secs(20)
            }))
        );
        assert_eq!(primary.calls(), 1);
        primary.release.notify_one();
    };
    let (probe_result, ()) = tokio::join!(failover.send(&probe), others);
    assert_eq!(probe_result.expect("accepted").provider, "primary");
}

#[tokio::test]
async fn a_refusal_by_the_primary_neither_fails_over_nor_opens_the_breaker() {
    let (failover, primary, fallback, _) = harness();
    let refusal = TransportError::Refused(Refusal::NotAllowlisted);
    for _ in 0..5 {
        primary.push(Err(refusal.clone()));
    }
    for _ in 0..5 {
        assert_eq!(
            failover.send(&message(Class::Security)).await,
            Err(refusal.clone())
        );
    }
    assert_eq!(provider(&failover).await, "primary");
    assert_eq!(fallback.calls().len(), 0);
}

#[tokio::test]
async fn an_overflowing_retry_after_opens_the_breaker_without_panicking() {
    let (failover, primary, _, clock) = harness();
    primary.push(Err(TransportError::retry_after(
        Duration::MAX,
        "429 slow down",
    )));
    assert_eq!(provider(&failover).await, "fallback");
    let held = failover.send(&message(Class::Transactional)).await;
    let Err(TransportError::Refused(Refusal::PrimaryDown { retry_after })) = held else {
        panic!("expected primary to stay open, got {held:?}");
    };
    assert!(!retry_after.is_zero());
    clock.advance(minutes(1));
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(primary.calls().len(), 1);
    clock.advance(Duration::from_hours(24));
    assert_eq!(provider(&failover).await, "primary");
}

#[tokio::test]
async fn a_zero_retry_after_counts_as_no_delay() {
    let (failover, primary, fallback, _) = harness();
    let zero_retry = TransportError::retry_after(Duration::ZERO, "429 retry now");
    primary.push(Err(zero_retry.clone()));
    primary.push(Err(timeout()));
    primary.push(Err(timeout()));
    assert_eq!(
        failover.send(&message(Class::Security)).await,
        Err(zero_retry)
    );
    assert_eq!(
        failover.send(&message(Class::Security)).await,
        Err(timeout())
    );
    assert_eq!(fallback.calls().len(), 0);
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(primary.calls().len(), 3);
}

#[tokio::test]
async fn a_one_day_clock_step_back_does_not_reset_the_fallback_share() {
    let primary = Arc::new(ScriptedTransport::new("primary"));
    let fallback = Arc::new(ScriptedTransport::new("fallback"));
    let start = UNIX_EPOCH + Duration::from_hours(24 * 100) + Duration::from_secs(5);
    let clock = Arc::new(SteppableClock::new(start));
    let policy = BreakerPolicy::RECOMMENDED;
    let failover = Failover::new(primary, fallback, policy, 2);
    let failover = failover.with_clock(clock.clone());
    failover.report_quota(1, 1);

    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(failover.fallback_used_today(), 2);

    // A small step back across UTC midnight keeps the day's share spent.
    clock.rewind(Duration::from_secs(10));
    assert_eq!(failover.fallback_used_today(), 2);
    assert_eq!(
        failover.send(&message(Class::Security)).await,
        Err(TransportError::Refused(Refusal::FallbackShareSpent))
    );
    // Stepping forward across that same midnight still does not reset it.
    clock.advance(Duration::from_secs(10));
    assert_eq!(failover.fallback_used_today(), 2);
    // The next UTC day resets normally.
    clock.advance(Duration::from_hours(24));
    assert_eq!(failover.fallback_used_today(), 0);

    // A clock that was far ahead and is corrected must not lock the share for good.
    clock.advance(Duration::from_hours(24 * 365));
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(provider(&failover).await, "fallback");
    assert_eq!(failover.fallback_used_today(), 2);
    clock.rewind(Duration::from_hours(24 * 365));
    assert_eq!(failover.fallback_used_today(), 0);
    assert_eq!(provider(&failover).await, "fallback");
}
