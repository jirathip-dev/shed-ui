# Several computers

Two computers that both run shed-ui can be linked. Agents on this one can then start, read, message and stop threads on the other, and you see those threads here.

1. On the other computer, open Settings, Devices and other apps, and press Make a code. Without a screen, run `shed-ui computer code` there. A code works once, for five minutes.
2. Here, open Settings, Machines, and press Link next to "Another computer with shed-ui". Enter the address your phone uses for that computer, and the code. In a terminal: `shed-ui computer link ADDRESS CODE`.

The address has to be https. [Tailscale Serve](phone.md) gives each computer one.

| What this computer may do there | |
| --- | --- |
| Read only | See projects, threads and what was said in them |
| Work that asks first | Also start threads whose agents ask you before they act, and change the ones it started. The project's preparation command does not run for them |
| Full access | Also start threads whose agents act without asking, change every thread and add projects |

A link goes one way. Give this computer's own address in the same form to link both ways. It ends after 30 days without use, when you press Forget here, or when you press Remove there under Devices and other apps. Links do not chain: a linked computer cannot use the links of the other one.

## Over SSH

A computer you reach with `ssh` needs no shed-ui and no address of its own. Install shed there first.

1. Run `ssh HOST` once in a terminal. It has to let you in with a key, without asking for a password.
2. Under Settings, Machines, press Set up next to "A computer you reach over SSH". In a terminal: `shed-ui-service computer ssh HOST --access full`.

shed-ui copies itself to `~/.shed-ui/bin` there, starts, and is linked. Nothing opens to the network: all of it goes through SSH, with your keys and your `~/.ssh/config`. When the connection breaks or that computer restarts, shed-ui connects and starts there again by itself.

| | |
| --- | --- |
| It runs another system, such as Linux | Build `shed-ui-service` for it and name the file in the form (`--build FILE`), or put it there yourself |
| shed-ui runs there already | The running one is linked |
| Update shed-ui there | On the computer's page. It restarts there |
| Forget it here | The connection ends. shed-ui there goes on until you stop it |

The link goes one way.

## On Linux

The service works on a Linux computer as it does on a Mac. It needs Git 2.31 or newer, because older ones do not know `git rev-parse --path-format`. It looks at the start, and both apps show it when Git is missing or too old.

| | |
| --- | --- |
| Name | The `PRETTY_HOSTNAME` of `/etc/machine-info`, or else the name in the network. `sudo hostnamectl set-hostname --pretty "Build box"` sets it |
| Staying awake while an agent works | With `systemd-inhibit`. Where the system has none or refuses it, the log says so once for each time that agents work, and everything else goes on |
| Open ports, memory and load | Read from `/proc`. Only servers of the same user are listed |
| Terminals | The shell in `SHELL`, or else `/bin/bash`, or else `/bin/sh` |
| New projects | Their first commit is by "shed-ui" when Git does not know your name. Your own commits need `git config --global user.name` and `user.email` |

## What agents do with it

The tool `computers` lists the linked ones. With one as `computer`, the tools `delegate`, `threads`, `thread_start`, `thread_read`, `thread_send`, `thread_stop` and `thread_change` work there. An agent never gets more there than the link allows, and never more than its own thread may do here. The project is found by the repository it comes from, so the folders can have different names. The other computer has its own copy, so an agent has to push what the work there needs.

When you name a computer that is not linked, the agent can put a card for it in the thread.

## Start a thread there

Once a computer is linked, a new thread has a choice of where it starts, next to the project. It needs a link that may do more than read. The thread begins at the same commit as here, so push that first. Without a worktree it works in the folder the project has there, as it is. Attachments go along. The page of the thread there opens.

The project has to be there too. With full access, Add a project on the computer's page clones it, beside the other projects.

### Where there is room

Turn on "Start new threads where there is room" under Settings, Machines. A new thread then goes to the computer with the most free processor and memory, unless you choose one yourself. Say for each computer whether it is preferred, normal, taken less often, or only when you choose it.

A thread only goes to a computer that has its project, agent and model, that answers within five seconds, and whose link allows what the thread may do. It stays here when it depends on work that was not pushed, or has no project. Its group goes along. A computer that is off for more than two hours on most days, such as a laptop, is only taken when no other has room. shed-ui learns that by itself in two days.

## Continue a thread there

Choose Continue on another computer from a thread's menu or Search (⌘K), then the computer. The conversation goes along, with commits you did not push, changes that are not committed and new files. The agent has to be done. You can also tell the agent to move, for example "I have to go, move this to my server". A card then asks for the computer, and the thread moves when the reply is finished. A message from you before then keeps it here, and so does Stop.

| | |
| --- | --- |
| Where it goes | Into a new worktree of the project with the same repository, on the same branch. When that branch is in use there, it goes on on a new one |
| The project is missing | With full access it is cloned there when you agree |
| Without a project | The folder goes along, up to 10,000 files. `.env` files and `node_modules` stay. A folder with links or repositories in it does not move |
| Stays here | Ignored files such as `.env`, scheduled tasks, and threads of its agents. Their work that was not pushed goes along as branches called `shed-ui/moved/…` |
| Does not move | More than 50 MB that was not pushed, a merge or rebase in the middle, submodules with work that was not pushed, new Git LFS files that were not pushed, a branch that has other commits there |

The thread here is only for reading afterwards, with a button that opens it there. More, Go on here takes that back, without what was done there. A long conversation arrives with its latest messages.

When the connection breaks during a move, shed-ui asks the other computer once a minute whether the thread arrived, and the thread here stays for reading only until then. If it did not arrive, it goes on here and says so. An older shed-ui there cannot answer that: look there yourself, and choose Go on here if the thread did not arrive. Going on here while nobody knows can leave you with both.

Over a link without full access the thread arrives as one that asks first. Its agent cannot use your other threads there, make tasks, or use the links of that computer. Its menu has Make it a normal thread, under Continue on another computer.

## Web hooks while this computer is off

A linked computer that stays on can take [web hook calls](hooks.md#while-this-computer-is-off) for this one and hand them over when it is back.

## What you see

A computer's page lists its open threads and starts new ones. A thread's page follows it live, and you can send a message, stop it or settle it. When its agent asks for something, you answer on that computer.
