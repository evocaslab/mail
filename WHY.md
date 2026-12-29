# Why this library

An application that signs users in by mail stops working when its mail provider stops. Each service then needs the same
few things: a way to notice the outage, a second route for the mails that cannot wait, a guard so a staging server does
not write to real people, and logs that never hold the link that signs someone in.

[lettre](https://lettre.rs/) does SMTP well, and this library uses it. It does not decide when to stop trying a
provider, which mail may use the second one, or what is safe to log. Those decisions are written here once, with a test
for each, instead of again in every service.

What it leaves out on purpose: queueing and retries (the application's outbox owns them), templates, HTTP provider APIs
and delivery tracking.
