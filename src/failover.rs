//! Circuit breaker on the primary transport and the fallback for security mail.
//!
//! The breaker reacts to what the provider says about itself, never to what a recipient says:
//! a [`TransportError::Rejected`] counts as an answer from a working provider.
//!
//! State lives in memory, per process: a restart closes the breaker and forgets the used share
//! (restore it with [`Failover::seed_fallback_used`]). A timeout can hide a mail the primary did
//! take, so a fail-over may deliver twice, under one `Message-ID`.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;

use crate::{
    clock::{Clock, SystemClock},
    message::{Class, Message, MessageId},
    transport::{Accepted, MailTransport, Outage, Refusal, TransportError, log_attempt},
};

/// What a held mail waits while another mail probes the primary.
const PROBE_WAIT: Duration = Duration::from_secs(20);
/// What a held mail waits while the quota is used up.
const QUOTA_WAIT: Duration = Duration::from_hours(1);
/// Fallback open time when a duration would overflow `SystemTime`.
const OVERFLOW_OPEN: Duration = Duration::from_hours(24);
const DAY_SECONDS: u64 = 86_400;

/// Opens the breaker when accepted security mail is not reported delivered in time. It needs the
/// provider's delivery events, fed to [`Failover::report_delivered`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryLag {
    /// How long a mail may stay without a delivery event.
    pub after: Duration,
    /// How many of the latest accepted security mails are watched.
    pub watched: usize,
    /// How many late ones among them open the breaker.
    pub late: usize,
    /// How long the breaker stays open then.
    pub open: Duration,
}

impl DeliveryLag {
    /// 2 of the last 5 without an event after 10 minutes open for 30 minutes.
    pub const RECOMMENDED: Self = Self {
        after: Duration::from_mins(10),
        watched: 5,
        late: 2,
        open: Duration::from_mins(30),
    };
}

/// The breaker's thresholds. There is no `Default`: start from [`BreakerPolicy::RECOMMENDED`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreakerPolicy {
    /// Open time after a refused credential or a blocked sending domain.
    pub hard_open: Duration,
    /// Transient failures in a row that open the breaker.
    pub transient_threshold: usize,
    /// The span those failures must fall within.
    pub transient_window: Duration,
    /// Open time after them; then one probe.
    pub transient_open: Duration,
    /// Share of the provider quota, in percent, from which it counts as used up.
    pub quota_percent: u8,
    /// Off (`None`) until delivery events reach the application.
    pub delivery_lag: Option<DeliveryLag>,
}

impl BreakerPolicy {
    /// 30 minutes for a hard failure; 3 transient failures within 5 minutes open for 10 minutes;
    /// quota at 95 %; no delivery-lag signal.
    pub const RECOMMENDED: Self = Self {
        hard_open: Duration::from_mins(30),
        transient_threshold: 3,
        transient_window: Duration::from_mins(5),
        transient_open: Duration::from_mins(10),
        quota_percent: 95,
        delivery_lag: None,
    };
}

#[derive(Debug)]
struct Watched {
    id: MessageId,
    accepted_at: SystemTime,
    delivered: bool,
}

#[derive(Debug, Default)]
struct State {
    /// `Some` while open; a past time means half-open.
    open_until: Option<SystemTime>,
    probing: bool,
    failures: VecDeque<SystemTime>,
    quota_used_up: bool,
    share_day: u64,
    share_used: u32,
    watched: VecDeque<Watched>,
}

impl State {
    fn open(&mut self, now: SystemTime, span: Duration) {
        let until = now
            .checked_add(span)
            .or_else(|| now.checked_add(OVERFLOW_OPEN))
            .unwrap_or(now);
        self.open_until = Some(self.open_until.map_or(until, |current| current.max(until)));
    }

    fn roll_day(&mut self, now: SystemTime) {
        let day = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() / DAY_SECONDS);
        if day > self.share_day || self.share_day.saturating_sub(day) > 1 {
            self.share_day = day;
            self.share_used = 0;
        }
    }
}

enum Route {
    Primary { probe: bool },
    Held(Duration),
}

/// Frees the probe slot even when the send future is dropped half-way.
struct ProbeGuard<'a>(&'a Mutex<State>);

impl Drop for ProbeGuard<'_> {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .probing = false;
    }
}

/// A primary transport behind a breaker, with a fallback for [`Class::Security`] mail only.
///
/// Other classes are refused with [`Refusal::PrimaryDown`] while the breaker is open, so the
/// outbox keeps them. The same [`Message`], hence the same `Message-ID`, goes down either path.
#[derive(Debug)]
pub struct Failover<P, F, C = SystemClock> {
    primary: P,
    fallback: F,
    clock: C,
    policy: BreakerPolicy,
    fallback_daily_share: u32,
    state: Mutex<State>,
}

impl<P: MailTransport, F: MailTransport> Failover<P, F> {
    /// `fallback_daily_share` is how many attempts this application may make through the fallback
    /// per UTC day.
    pub fn new(primary: P, fallback: F, policy: BreakerPolicy, fallback_daily_share: u32) -> Self {
        Self {
            primary,
            fallback,
            clock: SystemClock,
            policy,
            fallback_daily_share,
            state: Mutex::default(),
        }
    }
}

impl<P: MailTransport, F: MailTransport, C: Clock> Failover<P, F, C> {
    /// Replaces the clock.
    pub fn with_clock<C2: Clock>(self, clock: C2) -> Failover<P, F, C2> {
        Failover {
            primary: self.primary,
            fallback: self.fallback,
            clock,
            policy: self.policy,
            fallback_daily_share: self.fallback_daily_share,
            state: self.state,
        }
    }

    /// Opens the breaker on a signal from outside a send, such as a domain-status poll that reads
    /// `locked`, `revoked` or `invalid`.
    pub fn report_outage(&self, cause: Outage) {
        let now = self.clock.now();
        let span = self.open_span(cause);
        self.state().open(now, span);
    }

    /// Tells the breaker the application's own count against the primary's quota. From
    /// [`BreakerPolicy::quota_percent`] on, the primary is not used until a lower count is
    /// reported.
    pub fn report_quota(&self, used: u64, limit: u64) {
        let percent = u128::from(self.policy.quota_percent);
        self.state().quota_used_up = u128::from(used) * 100 >= u128::from(limit) * percent;
    }

    /// Feeds a delivery event to the delivery-lag signal.
    pub fn report_delivered(&self, id: &MessageId) {
        for watched in &mut self.state().watched {
            if watched.id == *id {
                watched.delivered = true;
            }
        }
    }

    /// Fallback attempts counted today (UTC).
    pub fn fallback_used_today(&self) -> u32 {
        let now = self.clock.now();
        let mut state = self.state();
        state.roll_day(now);
        state.share_used
    }

    /// Restores today's count after a restart.
    pub fn seed_fallback_used(&self, used: u32) {
        let now = self.clock.now();
        let mut state = self.state();
        state.roll_day(now);
        state.share_used = used;
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open_span(&self, cause: Outage) -> Duration {
        match cause {
            Outage::Auth | Outage::SenderBlocked => self.policy.hard_open,
            Outage::Down => self.policy.transient_open,
        }
    }

    fn route(&self) -> Route {
        let now = self.clock.now();
        let mut state = self.state();
        if let Some(lag) = self.policy.delivery_lag {
            let late = state
                .watched
                .iter()
                .filter(|mail| !mail.delivered)
                .filter(|mail| {
                    now.duration_since(mail.accepted_at)
                        .is_ok_and(|age| age >= lag.after)
                })
                .count();
            if late >= lag.late {
                state.watched.clear();
                state.open(now, lag.open);
            }
        }
        if state.quota_used_up {
            return Route::Held(QUOTA_WAIT);
        }
        let Some(until) = state.open_until else {
            return Route::Primary { probe: false };
        };
        match until.duration_since(now) {
            Ok(left) if !left.is_zero() => Route::Held(left),
            _ if state.probing => Route::Held(PROBE_WAIT),
            _ => {
                state.probing = true;
                Route::Primary { probe: true }
            }
        }
    }

    /// Feeds the primary's answer to the breaker; says whether the primary is now unusable.
    fn record(
        &self,
        message: &Message,
        result: &Result<Accepted, TransportError>,
        probe: bool,
    ) -> bool {
        let now = self.clock.now();
        let mut state = self.state();
        match result {
            Ok(_) | Err(TransportError::Rejected { .. }) => {
                // A late answer to a mail sent before the trip, or a probe overtaken by a new
                // outage, does not close the breaker.
                if state.open_until.is_none_or(|until| probe && until <= now) {
                    state.open_until = None;
                    state.failures.clear();
                }
                if let Some(lag) = self.policy.delivery_lag
                    && result.is_ok()
                    && message.class() == Class::Security
                {
                    state.watched.push_back(Watched {
                        id: message.message_id().clone(),
                        accepted_at: now,
                        delivered: false,
                    });
                    while state.watched.len() > lag.watched {
                        state.watched.pop_front();
                    }
                }
                false
            }
            Err(TransportError::Unavailable { cause, .. }) => {
                state.failures.clear();
                state.open(now, self.open_span(*cause));
                true
            }
            Err(TransportError::Transient { retry_after, .. }) => {
                let retry_after = retry_after.filter(|delay| !delay.is_zero());
                state.failures.push_back(now);
                while state.failures.front().is_some_and(|first| {
                    now.duration_since(*first)
                        .is_ok_and(|age| age > self.policy.transient_window)
                }) {
                    state.failures.pop_front();
                }
                if probe || state.failures.len() >= self.policy.transient_threshold {
                    state.failures.clear();
                    let span = retry_after.map_or(self.policy.transient_open, |delay| {
                        delay.max(self.policy.transient_open)
                    });
                    state.open(now, span);
                } else if let Some(delay) = retry_after {
                    state.open(now, delay);
                }
                state.open_until.is_some_and(|until| until > now)
            }
            // Nothing reached the provider, so nothing was learnt about it.
            Err(TransportError::Refused(_)) => false,
        }
    }

    async fn via_fallback(&self, message: &Message) -> Result<Accepted, TransportError> {
        let now = self.clock.now();
        let reserved = {
            let mut state = self.state();
            state.roll_day(now);
            let free = state.share_used < self.fallback_daily_share;
            if free {
                state.share_used += 1;
            }
            free
        };
        let result = if reserved {
            self.fallback.send(message).await
        } else {
            Err(Refusal::FallbackShareSpent.into())
        };
        log_attempt(self.fallback.name(), message, &result);
        result
    }
}

#[async_trait]
impl<P: MailTransport, F: MailTransport, C: Clock> MailTransport for Failover<P, F, C> {
    fn name(&self) -> &'static str {
        "failover"
    }

    async fn send(&self, message: &Message) -> Result<Accepted, TransportError> {
        let security = message.class() == Class::Security;
        match self.route() {
            Route::Held(retry_after) => {
                if security {
                    self.via_fallback(message).await
                } else {
                    let result = Err(Refusal::PrimaryDown { retry_after }.into());
                    log_attempt(self.primary.name(), message, &result);
                    result
                }
            }
            Route::Primary { probe } => {
                let guard = probe.then(|| ProbeGuard(&self.state));
                let result = self.primary.send(message).await;
                log_attempt(self.primary.name(), message, &result);
                let unusable = self.record(message, &result, probe);
                drop(guard);
                if security && unusable {
                    self.via_fallback(message).await
                } else {
                    result
                }
            }
        }
    }
}
