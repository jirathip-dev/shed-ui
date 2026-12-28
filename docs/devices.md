# Simulators and phones

An iPhone simulator, an Android emulator or an Android phone can stand beside a thread. You see its screen under Live and use it, and the agent can test its work on it.

## Turn it on

Settings, More, Simulators and phones. Everything is off until you turn it on there. The page then lists what each computer has and what is missing.

| To use | The computer needs |
| --- | --- |
| iPhone and iPad simulators | A Mac with Xcode |
| Android phones | The SDK Platform-Tools, and USB debugging allowed on the phone. For one without a cable run `adb pair` and `adb connect` once |
| Android emulators | The Android Emulator and a virtual device made in Android Studio |
| Touch on simulators, and agents | Node.js 22.12 or newer and two helpers from npm, `serve-sim` and `agent-device`, which **Get them** puts into shed-ui's own folder |

A real iPhone is never listed or used.

## Beside a thread

Choose **Open a simulator or phone** in Search (⌘K), or **Simulators and phones** in a thread's menu on the iPhone. A device that is off starts first. Its screen is then under Live:

- Click or tap, drag or scroll, and write. The buttons above it are Home, Back, the open apps, power and turning.
- The gear opens its settings: light or dark, text size, contrast, motion, VoiceOver and other accessibility settings, network, location, permissions of an app, links, starting and stopping an app, and a test notification.
- Close takes it away from the thread. It goes on running until you turn it off.

You see it as live video while somebody looks. Still pictures, a few times a second at most, take its place:

- on a simulator without the helpers, and while it is turned on its side;
- on Android without `ffmpeg` on the computer the device is at (`brew install ffmpeg`).

With Xcode 27, writing on a simulator goes through `agent-device` when its Device Hub window is not in front. The first time that takes about two minutes, since it builds a helper.

## Agents

Agents get the tools `device_list`, `device_open`, `device_do`, `device_picture` and `device_close`. `device_do` runs one `agent-device` command on a device that is open beside its thread, and cannot choose another one. Turn the tools off under Settings, Tools and secrets.

A real phone is asked for each time it is opened, unless the thread has full access.

## Another computer

**Another computer with devices** adds a Mac or a Linux computer by its SSH address. It needs a key that works without a password. shed-ui does not have to be there; the helpers go into `~/.shed-ui/devices`. An app on such a device does not reach `localhost` of this computer.
