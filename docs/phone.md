# Using a phone

The service listens on its own computer only. Tailscale Serve puts it on your tailnet with TLS, for your devices alone.

1. Install Tailscale on the Mac and the phone and sign in to the same tailnet.
2. On the Mac, once: `tailscale serve --bg 7795`. It prints an `https://…ts.net` address.
3. In the Mac app open Settings, Devices, and choose **New pairing code**.
4. In the iOS app enter the address and the code.

The code works once and for five minutes. To cut a device off, remove it under Devices. `tailscale serve reset` takes the
service off the tailnet; it also removes anything else you serve that way.

Do not use `tailscale funnel`, which would put the service on the public internet. [Web hooks](hooks.md) and [guest links](guests.md) have
ways of their own.
