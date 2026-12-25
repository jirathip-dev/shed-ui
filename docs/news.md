# News for other apps

An app you let in under Settings, Other apps, can follow what happens here instead of asking again and again. It speaks the [events extension](https://modelcontextprotocol.io/seps/3415-events-extension) of MCP at `/mcp`, with the same token as the tools. The extension is a proposal, so its error numbers may still change.

| Event | When |
| --- | --- |
| `thread.run_settled` | The agent stopped: completed, stopped, limited or failed |
| `thread.needs_input` | The agent waits for you |
| `thread.input_resolved` | What it waited for was answered, or it no longer waits |
| `thread.guest_request` | A guest wrote something |
| `thread.guest_request_resolved` | That message was sent, dismissed, or ended with its link |
| `pr.watch_wake` | A watched pull request changed and its thread heard of it |
| `workflow.run_started`, `workflow.needs_input`, `workflow.run_ended` | How a workflow goes on |

An app can narrow each of them with `threads`, `projects` (both by id) and `workflows` (by name). Threads that an agent handed to another one are left out unless `subagents` is true. An event names the thread and says what happened. It never holds the conversation or a guest's words, which the app reads with its tools. The lines of `pr.watch_wake` can hold words of people who commented.

## Three ways to follow

| Way | Method | Good for |
| --- | --- | --- |
| Asking | `events/poll` | A script that looks now and then |
| An open line | `events/stream` | An app that runs beside this one |
| A web hook | `events/subscribe`, `events/unsubscribe` | A service somewhere else |

The latest 1,000 events are kept until the service stops. An app that was away longer hears `truncated: true` and goes on from what is left.

## Web hooks

- The address must be public and start with `https://`. Name other hosts, such as one in your tailnet, under Settings, Other apps, "Allow a host…". Redirects are not followed.
- The address is asked first with a `verification` message and must send its `challenge` back.
- Every call is signed as [Standard Webhooks](https://www.standardwebhooks.com) writes it, with the secret the app gave.
- Calls come one after another. A failed one is tried again after 1, 4, 16, 64 and 256 seconds and then given up. 410 and 413 give it up at once.
- A subscription lasts an hour at most. The app renews it by asking again, also after the service was started anew. An app has up to 32.
- When you remove the app, its address gets one last `terminated` message.
