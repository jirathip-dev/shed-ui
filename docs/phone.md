# Using a phone

The service listens on its own computer only. Tailscale Serve puts it on your tailnet with TLS, for your devices alone.

1. Install Tailscale on the Mac and the phone and sign in to the same tailnet.
2. On the Mac, once: `tailscale serve --bg --https=7795 http://127.0.0.1:7795`. It prints an `https://…ts.net:7795` address.
   The port of its own leaves alone what you already serve; `tailscale serve --bg 7795` would replace your main address.
3. In the Mac app open Settings, Pair a phone, and choose **New pairing code**.
4. In the iOS app enter the address, with `:7795`, and the code.

The code works once and for five minutes. To cut a device off, remove it under Pair a phone. `tailscale serve --https=7795 off`
takes the service off the tailnet. Do not use `tailscale serve reset`, which removes everything you serve.

Do not use `tailscale funnel`, which would put the service on the public internet. [Web hooks](hooks.md) have a way of
their own.

## Adding a project

When you add a project, a paired phone sees the names of the Git projects and of the folders in your home folder, when Git was
last used in each and how many folders it holds: no files, no hidden folders and nothing outside the home folder, also not
through a link. On a Mac, Documents, Desktop, Downloads and the like are opened only when you tap them; macOS may then ask at the
Mac.

## Notifications

Turn them on in the settings of the iOS app. Without more, the app looks for news when iOS lets it, which can be late.

To be told at once, open Settings, Devices and other apps, Phone notifications, and give the computer a key for Apple's push service: the key ID, the
team ID and the text of the `.p8` file, or an `op://` reference to it. The key must belong to the team that signed the app.

A server that holds the key for several apps can stand in between. Enter its address up to and without `/3/device`, and what it
knows this computer by as key ID, team ID and key. It is reached over https, or on this computer.

Apple sees which app and phone an alert is for, a sentence such as “A thread needs your answer”, and the id of the thread. It
sees the title of the thread only when you allow that. The app reads everything else from your computer.
