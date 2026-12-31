# The control thread

One thread can keep an eye on the others. Choose it in its menu or under Settings, Control thread. There is one for each
computer, and only a person can choose it: agents and other apps have no tool for that.

| What | How |
|---|---|
| Place | Above every list, in every order. No rule settles it, and it cannot be settled or snoozed. Archiving it makes it a normal thread, and so does a move to another computer once it arrived |
| News | A saved list. A line comes on it when a thread fails, needs you, reaches its usage limit or is done, in the same save as that change. A helper counts for the thread it works for, also one on another computer: its line says on which one it is, and that only the person can answer it there. That a helper is done is told to the thread it works for and not here, wherever the helper runs. A thread that somebody stopped is no news. One whose turn is over while a command of it still has to end is not done yet, see [turn-rule.md](turn-rule.md). Of its own helpers the control thread hears as every thread does: in a message of its own, see [turn-rule.md](turn-rule.md) |
| Its number | Every line gets a number that no other ever had or gets. A message names the numbers it carries, and only those leave the list |
| Telling | One message for several lines, at most 20, the oldest first, each with a link. A line leaves the list only when the agent has that message. When something is over by then, the line says so |
| When | Never during a turn. While it rests: a minute after its last turn, with nothing waiting. Between two turns: right after one that ended well, when the oldest line is at least a minute old. Then the news goes before the next message of an agent, a task or an app, so a thread that is written to all the time hears it too. What you wrote goes first. None goes while a stop is not settled, it asks you something, it is at its usage limit, or you write to it, also right after a restart. Two messages with news are at least 5 minutes apart, at rest and between turns. You can change that on the page, down to one minute. After a turn for news a message that waits always goes first, so news and messages take turns however long a turn is |
| Choosing | You choose the kinds. With `control_hear` it can leave some out, or mute threads. What is left out leaves the list too, and does not come later |
| Orders | Your own text. A new session hears it, with what is open now and the note it wrote with `control_note`. It hears them again when you change them |
| Starting over | By hand, or by itself when its context is 80 % full. See below |
| What is open | It hears that at the start of a session and reads it with `open_now`: what needs you and why, what works, and what was done today. A long list comes in parts. The tool changes nothing |
| After a restart | When its agent is gone, it hears that shed-ui started again and what is open |
| Another one takes over | The new one gets the news that nobody has yet, also when there was none in charge for a while. The former one keeps nothing and its tools are refused The question names who was in charge when it was asked; when that has changed, nothing happens and you read who is in charge now |
| Several questions | Each open question of a thread is a line of its own, also when it came second. It is known by its id and its words together, so another question under an old id counts as new. It then also has another id for the apps, so an answer to the old card is refused |
| A long list | From 200 lines on, the oldest turns that were done become one line with their count, and then the failures of one thread. A question is never put together with another |
| Rights | The ones it has as a thread. Being the control thread adds none |
| Problems you report | Report a problem in a thread's menu shows a text with the thread's link, the time, the versions and the last problems of the log, and says those only in shed-ui's own sentences, with a … for all else. It arrives here as a message when you send it. Without a control thread you copy it |

A turn that ends without a word leaves no mark for you to look at.

It hears of the threads of this computer. With `computer`, its tools read and change threads of linked ones, as in every
thread; see [computers.md](computers.md).

## When a message does not arrive

| What happens | The lines in it |
|---|---|
| shed refuses it, or the agent does not start | stay on the list. They are told again after 30 minutes, or after a turn that ends well before that |
| shed does not answer | stay, unless the agent begins a turn with exactly that message |
| The service restarts meanwhile | the same |
| You press Stop before the agent has it | stay |
| Another thread becomes the control thread meanwhile | go to the new one too |

Messages that waited behind it then wait for you, as behind any other message that did not go. Until you send or remove them
the news waits as well.

## Starting over by itself

When its context is 80 % full and nothing of it is under way, helpers too, the thread is asked to write its note. It gets a
new session only when that turn ended well, the note was written before that turn ended, and nobody wrote to it since, or into that turn. When that does
not work, it is asked once more after 30 minutes. Then the page says that you have to do it. The conversation stays to read.

A scheduled task that starts a new session each time runs in the session as it is there.

## What is saved together

All of it is one record under the key `control`: your orders and choices, which thread is in charge with its note and
choices, the list and the last number. `World::write` saves it, in one transaction with the threads that change with it, also
when the service puts things right at its start. Only `World::delete` writes it too, together with the deletion. `Thread.control` only follows from it. So a stop
at any moment leaves the state from before a change or the one after it.

A record that cannot be read is put aside under `control unreadable …`, a new one takes its place, and the person is told:
once as a warning in each app, and in a note at the top of the page of the control thread until they remove it. The log has it
too.

A change that already happened, such as the end of a turn, counts at once and is saved as soon as the disk takes it. Its
line of news is not told before that.

## An app from outside

An app with full access can do the same: it hears of the events in [news.md](news.md) and uses
`threads`, `thread_read`, `thread_send`, `thread_start`, `thread_stop`, `thread_settle` and `thread_change`. An app that has
to ask first is refused where a thread acts without asking, and one that may only read changes nothing.

## For the apps

The words and the rules are in `crates/core/src/control.rs`, so both apps only draw:

| What | From core | For Swift |
|---|---|---|
| Its part of the list, always the first | `ListKind::Control` in `Store::parts` | `parts` |
| Its mark | `Thread.control`, labelled `control::NAME` | `controlName()` |
| What its menu offers, and the menus of the others | `Store::control_menu`; actions like those of a page, with their questions | `controlMenu(thread:)` |
| Whether a menu offers Settle and Snooze | `Thread::can_be_put_away` | `threadCanBePutAway(thread:)` |
| How many threads need you, for its row | `Store::need_you` | `board()`, whose `need` the app keeps |
| What to say while there is none | `Store::control_hint` | `controlHint()` |
| The person writes | `Session::writes`, on every change of the text in a composer. It tells the service only for the control thread, and at most every 20 seconds, but at once when the control thread changed and 2 seconds after a lost connection | `writes(thread:text:)` |
