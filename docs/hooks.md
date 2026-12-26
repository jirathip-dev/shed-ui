# Starting a task from another program

A scheduled task can start when another program calls an address instead of at a time. Choose **When another program
calls** in its form. The task's page then shows the address.

```sh
curl -X POST http://127.0.0.1:7795/hook/<key> -H 'content-type: application/json' -d '{"title": "Login fails"}'
```

## The prompt

| Write | To get |
|---|---|
| `{{body.pull_request.title}}` | A value of the JSON that was sent; a number leads into a list |
| `{{body}}` | All of it, also when it is not JSON |
| `{{headers.x-github-event}}` | A header |
| `{{query.team}}` | A part of the address after `?` |
| `{{request}}` | Everything together |

What is missing becomes nothing. What was sent stands in tags of its own, the agent is told to treat it as data, and it
cannot name files, skills, commands or threads.

## Which calls count

- **Only when**: one condition a line, `body.action = opened, reopened` or `body.draft != true`. All must hold.
- **Counts once for each**: a value that tells events apart, such as `{{headers.x-github-delivery}}`. The same one does
  nothing for seven days.
- **Gather events for each**: events with the same value make one run, with the last of them, when the time is over.
- **Calls are signed**: the sender signs the body with a shared secret (HMAC-SHA256, hex, with or without `sha256=`).
  GitHub does it in `x-hub-signature-256`.

An address takes 60 calls a minute of up to 1 MB. **Calls** on the task's page shows the last 20 and what came of them.

## Who can call

The service listens on its own computer only. With [Tailscale Serve](phone.md) your own devices reach the address too. A
site on the internet, such as GitHub, does not. Tailscale Funnel can open the hooks alone to it, on a port of their own:

```sh
tailscale funnel --bg --https=8443 --set-path=/hook http://127.0.0.1:7795/hook
```

First look at `tailscale serve status`. When port 8443 already serves something, use another one that Funnel allows, 443 or
10000: Funnel opens a port as a whole, so everything on it would be on the internet.

Do that only with signed calls, and never for the whole service.

## While this computer is off

A call to this computer is lost while it sleeps. A [linked computer](computers.md) that stays on can take the calls
instead: choose **Have them held…** on the page of a task or a workflow with a web hook. The link must allow more than
reading.

- Every web hook of this computer then has a second address, on that computer. Give the sender that one. The page shows
  it; it is under `/hook` too, so the Funnel rule above, set there, covers it.
- **Where others reach it** is the public address of that computer when it differs from the one the link uses, such as
  `https://mac.example.ts.net:8443` with Funnel. A computer linked over SSH always needs it.
- While this computer is on it fetches each call within seconds. After it was off it takes the waiting ones in the order
  they came. Conditions, signatures and gathering work as always, here: the secret never leaves this computer, so the
  other one answers `held` to unsigned calls too, and they are dropped later.
- Calls wait for a day, at most 1000 of them and 64 MB. The address takes 60 calls a minute for all web hooks together.
- **Skip held calls older than** in a task's form leaves out what is no longer worth a run. They show as "Too late".
- A call is dealt with again when this computer stops in the middle of it. Set **Counts once for each** if that matters.
