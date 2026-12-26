# Guest links

A guest link lets one person read one thread in a browser, live, without an account or an app.

1. Turn on "Threads can be shared with a guest" in the settings under Guests, and give the address of this computer that
   the guest reaches.
2. Choose "Share with a guest" in the thread's menu, then "Make a link".
3. Send the link to one person. It works in the first browser that opens it, for 24 hours.

What the guest writes does not reach the agent. It waits at the thread, which says "Request" in the list, until you
choose Send or Dismiss. Sent, it is a message of yours, with the access that the thread has. A message can bring up to
4 files with 10 MB together. Look at them first.

The guest sees the messages with their files, plans, the names and details of tool calls, and the question the thread
waits on. The changes to files, the other files, other threads, and every setting stay with you. What an agent printed
into a message is visible, so share only threads that may be read.

"Stop sharing", a new link, archiving or deleting the thread ends the link and throws away what still waited. Turning
guest links off holds all of them until you turn them on again.

## An address for guests

The service listens on its own computer only. A guest in your tailnet reaches it over [Tailscale Serve](phone.md). For
anybody else, Tailscale Funnel can open the guest pages alone to the internet, on a port of their own:

```sh
tailscale funnel --bg --https=8443 --set-path=/guest http://127.0.0.1:7795/guest
```

First look at `tailscale serve status`. When port 8443 already serves something, use another one that Funnel allows, 443 or
10000: Funnel opens a port as a whole, so everything on it would be on the internet.

The address to give in the settings is then `https://…ts.net:8443`. Whoever finds it sees an empty page: a thread shows
only with the secret of its link. `tailscale funnel --https=8443 off` closes it.
