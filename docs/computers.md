# Several computers

Two computers that both run shed-ui can be linked. The threads of the other one are then in your list too, and agents on this one can start, read, message and stop threads there.

1. On the other computer, open Settings, Devices and other apps, and press Make a code. Without a screen, run `shed-ui computer code` there. A code works once, for five minutes.
2. Here, open Settings, Machines, and press Link next to "Another computer with shed-ui". Enter the address your phone uses for that computer, and the code. In a terminal: `shed-ui computer link ADDRESS CODE`.

The address has to be https. [Tailscale Serve](phone.md) gives each computer one.

| What this computer may do there | |
| --- | --- |
| Read only | See projects, threads and what was said in them |
| Work that asks first | Also start threads whose agents ask you before they act, and change the ones it started. The project's preparation command does not run for them |
| Full access | Also start threads whose agents act without asking, change every thread and add projects |

A link goes one way. The form links both ways when you leave that switch on. shed-ui knows this computer's address once a phone or another app came that way; before that the form asks for it. In a terminal: `--back ADDRESS`.

What you may do there yourself is a setting of its own: see [The list of all computers](#the-list-of-all-computers).

A link ends after 30 days without use, when you press Forget here, or when you press Remove there under Devices and other apps. Links do not chain: a linked computer cannot use the links of the other one.

## The list of all computers

One list has the open threads of this computer and of the linked ones, in the same groups: Needs you, Working, Done, Quiet. It is there as soon as a computer is linked.

| | |
| --- | --- |
| What a link lets you see | Every link shows all open threads there, also one that may only read |
| What you may do there | With full access everything. Otherwise write to, stop and settle threads that were started from here, unless that computer lets you do it in every thread. A link both ways, made in the app, starts with that on both computers. A link that may only read never gets it by itself. One that goes one way, is older, or was made over SSH or in a terminal starts without it. Turn it on for those on that computer: Settings, Devices and other apps, "Let me answer from there" |
| How you see it | The thread says what you did and from which computer, such as "Answered from Mac mini" |
| How you end it | With full access there is no switch. Forget the link here or remove it there, then link again with another level. On other links you can turn it off at once on either computer. There with "Do not let me answer from there", also while this one is off. Here on that computer's page with "Do not let me answer there". That side alone is enough, and only the side that turned it off can turn it on again |
| What agents may do there | Only what the link allows. That switch gives them nothing, and no agent can answer a question for you |
| Whom the switch trusts | shed-ui on the linked computer. Your computer can't see who pressed the button there. The tools of agents don't have it, but an agent with a shell there works as the same user and could read the key of the app. Turn the switch off for a computer whose agents you don't trust that far |
| What is done only there | Cards that lead to a page of that computer: link another computer, move a thread, sign in. From here you can decline them |
| A computer sleeps or is off | Its last known threads stay, and say since when it is asleep. Nothing waits for it. The rows are saved, so they are there after a restart too |
| An older shed-ui there | Its page works as before, but its threads are not in the list |
| A thread is there once | An agent that works there for a thread here stays inside that thread. One that moved there is shown there, and the one here is under Settled |
| Projects | The same repository is one project. One that is only there stands in the list too, and a new thread in it starts there |
| Notifications | The computer your phone is paired with tells you of threads elsewhere too, with the name of the computer. A phone that is paired with both is told by the one the thread is on |

This computer asks each linked one what is new in its list. That one answers when something is, after at most 50 seconds. It sends the threads that stand differently, not what an agent does at the moment, at most 200, and never the threads it knows from others. One that does not answer is asked again after 15 seconds, then every two minutes, and at once when you open an app. `far/shown.rs` and `far/list.rs` have the rules.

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

## When something is wrong with one

Both apps show a short warning at the top, once for each problem, and a click opens the page that helps: that computer, or the
sites when Git is the problem. As long as a computer has one, the row of Machines in the settings says it in amber, and so do
the computer's row and page.

| | |
| --- | --- |
| Its disk is almost full | Less than 5 GB are left, on this computer or a linked one. It is over at 6 GB. A linked one with an older shed-ui does not tell |
| It cannot be reached | Only while an agent works there that was started from here, and only after it did not answer three times, a minute apart. A computer that sleeps or is off with nothing of yours running is no reason, and neither is one that starts again |
| Git does not work here | It is missing or too old |

A busy computer, or one that is low on memory, gives no warning. Health says so, and a busy one has a mark in the list of machines.

This computer asks each linked one every ten minutes how it is, and every two minutes while something of yours runs there.
`far/look.rs` has the rules.

## What agents do with it

The tool `computers` lists the linked ones. With one as `computer`, the tools `delegate`, `threads`, `thread_start`, `thread_read`, `thread_send`, `thread_stop` and `thread_change` work there. An agent never gets more there than the link allows, and never more than its own thread may do here. The project is found by the repository it comes from, so the folders can have different names. The other computer has its own copy, so an agent has to push what the work there needs.

### Agents that work there for a thread here

An agent that a thread hands work to with `delegate` stays part of that thread. The list "Agents" beside the thread holds the ones on this computer and on others: the title, the computer, what it does and for how long. The ones that are done are under "Previous agents". A click opens the agent's thread, wherever it runs.

| | |
| --- | --- |
| It asks for something | The thread here shows "Needs you", also in the row of the thread and in an alert, and says on which computer to answer |
| It is done, fails, asks or is stopped there | The agent here is told of each event once, when its turn is over, together with what agents on this computer did: two questions are two events. Not when it waited for the answer or read it already. The control thread hears when it asks or fails, as with helpers here |
| It rests | Only then it is over: nothing runs or is queued there, and it does not go on by itself after a usage limit. That computer decides it. Stopped is not called done |
| Another thread, or you, write to it | It is followed again for the thread that started it, and that one is told |
| The computer does not answer | The list says so and keeps what was known last. Nothing is started a second time |
| The answer to a start or a message is lost | Each has a name that is saved before it is sent. shed-ui asks what became of that name and never sends it again. When it did not arrive after five minutes, the agent here is told so |
| An older shed-ui there can't say that | After five minutes the row says "Not known whether it began on" that computer. It counts as over, and a click shows what is there. The agent here is told the same |
| It is done and gets a message | It is at work again, and takes a place like a new one |
| You stop the thread here | The agents elsewhere work on. The list offers to stop them, each only in the turn it was in when you saw the offer. The agent here hears of them again when you go on |
| The thread is to move to another computer | Not while one of them works or something is still to be told, also when its computer does not answer. News of an agent on this computer holds it only when the thread would hear it soon: not when it failed, is at its usage limit or went on 30 times. The reason says which |
| How many at once | Eight for each thread, on all computers together |
| The computer is forgotten, or its link may only read or was ended there | The agent moves to "Previous agents". Nothing more is heard of it, and what was not told yet is told to nobody |

The news that agents get is about threads that their computer started itself, and only over a link that may do more than read. With an older shed-ui there, this computer asks every 20 seconds.

A thread that another computer started keeps a log for it: that it asked, failed, was done or was stopped, each under a number and in the same save as the change. The other computer keeps the last number it has, and asks which of the names it sent have arrived. So nothing is lost or told twice, whichever of the two starts again in between. When the numbers there went back, it begins again from how the thread stands. `far/errand.rs` has the rules, `Record.words` what an agent still has to be told.

When you name a computer that is not linked, the agent can put a card for it in the thread.

## Start a thread there

Once a computer is linked, a new thread has a choice of where it starts, next to the project. It needs a link that may do more than read. The thread begins at the same commit as here, so push that first. Without a worktree it works in the folder the project has there, as it is. Attachments go along. The page of the thread there opens.

When the answer of that computer gets lost, your message keeps waiting and is asked for again under the same name, so it starts once. A real refusal gives it back to you. An older shed-ui there can't tell a repeated start: then the message comes back at once and says to look there first.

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

A computer's page lists its open threads and starts new ones. A thread's page follows it live. You can send a message, stop it, settle it and answer what its agent asks, as far as [the link lets you](#the-list-of-all-computers).
