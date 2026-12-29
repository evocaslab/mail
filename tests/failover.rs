//! The breaker rules, the fallback share and the staging guard, over scripted transports.

mod common;

use std::{
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use common::{message, recipient};
use mail::{
    BreakerPolicy, Class, DeliveryLag, Failover, MailTransport, ManualClock, MemoryTransport,
    Outage, Refusal, ScriptedTransport, StagingTransport, TransportError,
};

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
    assert_eq!(provider(&failover).await, "primary");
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
