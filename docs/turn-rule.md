# When a turn is over

The rule for a message that a person sends while the agent works. Check every change of `crates/service/src/calls/queue.rs`, `calls/launch.rs`, `hub.rs` and `world.rs` against the table.

- **A** is the running turn.
- **B** is a message that a person sends into it, or a scheduled task that is set to join a running turn.
- **C** is the next waiting prompt: a message, the prompt of a scheduled task, "Continue where you left off".

## The rule

**A turn is over when it has ended and shed has said what became of every message that went into it. Until then the thread shows "Working". C starts only when the turn is over.**

There is one state for this, not a second kind of "idle". Everything that asks whether a thread is busy gets the right answer without knowing about B.

## Every state

| # | State | Shown as | What waits | Until | Then |
|---|---|---|---|---|---|
| 1 | Nothing runs, nothing is open | Idle or Failed | nothing | a prompt comes | 2 |
| 2 | C is on its way to the agent | Starting | everything else. No message can join | the turn of C begins | 3 |
| | | | | shed refuses C | 1, and the error is shown. C waits again, first in the queue, with its files and also when it was sent directly. It leaves the timeline, and goes when the person says so |
| | | | | nobody can know whether shed got C | 1, and the error is shown. A C that was sent directly stays in the timeline. One from the queue waits there again, and leaves it when the turn of C begins after all |
| | | | | the agent is gone | 1, C is never sent twice by itself |
| | | | | the person presses Stop | 1, and the thread says that it was stopped before the agent started. What else is queued waits for the person |
| 3 | A runs, no message is open | Working | C | A ends | 1, and C goes |
| | | | | the person sends B into it, or presses "Send now" on C | 4. C joins A as a B |
| | | | | the agent is found gone | 1, and C goes |
| | | | | the person presses Stop | the turn is ended, 1. C waits for the person |
| 4 | A runs, B is open | Working | C | `joined` | 3 |
| | | | | `failed` | 3, and B waits for the person |
| | | | | the person sends another message into it, or presses "Send now" on C | 4, with one more B. While shed has not confirmed the one before, it waits in the queue instead, and C goes first there |
| | | | | A ends first | 5 |
| | | | | the agent is gone | 1, B waits for the person, and C goes |
| | | | | the person presses Stop | the agent is stopped, 1. B and C wait for the person |
| 5 | A has ended, B is open | Working | C, moves, the usage limit, "done" notices | `joined` | 1, and C goes |
| | | | | `failed` | 1, B waits for the person, and C goes |
| | | | | `new_turn`, and the turn of B begins | 3 with the turn of B. C waits until that one is over |
| | | | | another turn begins, such as the one shed starts after a change of account | 4 |
| | | | | the agent is gone | 1, B waits for the person, and C goes |
| | | | | the person presses Stop | the agent is stopped, 1. B and C wait for the person |
| | | | | 2 minutes of silence | the service stops the agent and says so. When it is gone: 1, B waits for the person, and C goes |
| 6 | The agent asks something | Approval | as 3 or 4 | the answer | 3 or 4 |

**B waits for the person** means: it stays in the timeline, a line says that the agent did not get it or may not have got it, and it stands first in the queue with "Send now", "Edit" and "Remove". It is never sent again by itself.

**When the agent is stopped with B open,** the line in the thread says that it was stopped, and that work it still had in the background ended with it.

## Stop

**The tap on Stop writes one mark, in one save, on the thread and on every helper of it that works: this stop is meant for the turn that runs now. While a thread has a mark, nothing in it starts by itself and nothing joins by itself: no C, no task, no going on after a usage limit, no news of a pull request. Its agent gets no new helper, here or on another computer.** What the agent does meanwhile is taken in as it is.

The mark goes in three ways only: shed refuses that stop, the turn is over by the rule above, also when its agent was killed or is gone, or the person goes on. They do that with a new turn, or, when no answer is awaited any more, with a message into the turn or "Send now". When the turn is over, the answer decides about the queue by the table below. A mark is saved, so it is there after a restart. One without an answer then counts as a stop that had none.

shed is asked to cancel the turn, or to end the agent when B is open or the agent is starting.

| shed's answer | What becomes of the turn | What was queued up to the answer | What is queued after the answer |
|---|---|---|---|
| Taken, or the agent is gone | it ends as stopped | waits for the person | goes |
| Refused, or shed was not reached, or could not say whether the agent is there | it goes on, as if nobody had pressed Stop | goes | goes |
| None | it goes on, and the stop stays asked | waits for the person | waits for the person as well, also a message of the person. Only what is queued after the end of the turn goes |

- **Two stops never mix:** each tap has a mark of its own. A mark whose answer is still awaited stays. Of the others the last one of each kind is enough, so many stops for silence never push out the one of the person. A refusal takes only its own mark away, and a stop that finds its mark gone asks shed nothing. So a turn that the person begins after the tap is never hit.
- **The agent has helpers:** shed is asked for it and for each helper at the same time, and each answer settles only the thread it is for. A helper that shed does not stop goes on, and the person is told which one.
- **An agent wants to start or message another one:** the service looks for a mark when that begins and again right before it happens, since preparing a folder or asking another computer takes time. When the turn was stopped in between, it does not happen, also when the mark is gone again because the agent was killed. Work that had just started on another computer is stopped there, but only in the turn that was started: `thread_start` names that turn, and `thread_stop` with that name does nothing to a later one. When that turn is over, the stop fails, or the other computer is older and names no turn, nothing is stopped there and the agent hears which thread it is. `thread_stop` refuses a name that is no number above 0, and takes only a missing one for "whatever runs".
- **Every end of a turn settles its marks,** when no answer is awaited any more: a turn that ran, one that failed before its agent had the prompt, a thread that has arrived from another computer, and what a restart cut short. `Record::ends` is the only place that ends a turn.
- **The turn ends by itself while the answer is awaited:** how it ended is kept: done, failed or at its usage limit. The answer only decides what goes on, by the same table.
- **The turn ends after a stop that had no answer:** the stop is settled as if it was taken. What waits goes only when the person says so.
- **The person presses Stop again:** shed is asked again, and the new answer settles it. When that is a refusal and the stop before had no answer, that one stays asked.
- **The person presses "Send now" on C, or sends a message into the turn, after a stop that had no answer:** that is the person's word, so the stop is no longer asked and the queue goes on.
- **The agent is starting:** the same table. A turn that ends as stopped says "Stopped before the agent started". Without an answer, a prompt that the agent does not have yet is not given to it, and the turn ends as stopped.
- **The service restarts before the answer:** the stop counts as one that had no answer.
- **The database refuses to save that a stop is asked:** shed is not asked, and nothing changes.
- **The 2 minutes are over:** the service asks for the stop. It is settled in the same way, only that C does not wait for the person.

**A message on its way into A** finds its place before anything starts by itself: it is with the agent, or at the end or the front of the queue, or it begins a turn. So when A ends and shed then says that the agent is gone, B goes first, then C. When the person pressed Stop while B was on its way, B stands first in the queue and waits for the person like C, unless the stop is refused.

## Who may start a turn

What a person sends starts at once when no turn runs. **Everything that starts by itself asks first whether the thread is held back, and whether its reason still holds, under the same lock that takes the prompt.** The thread is held back while it has the mark of a stop or a message is on its way. All of them ask `held_back`, and what an agent does for itself asks `still`.

| What starts by itself | Its door | While the thread is held back |
|---|---|---|
| C after the end of a turn, after a stop is settled, after a start of the service, and after a thread arrived from another computer | `send_due` | it stays in the queue |
| A scheduled task or a web hook in its own thread | `send_when`, when the task still wants it | it is queued, before shed is asked anything. It joins no turn whose stop is asked |
| A message of another agent, or of an app outside | `accept_itself` | it is queued |
| "Continue where you left off" after a usage limit | `accept_itself`, when the thread is still at its limit, due and not stopped | nothing is sent. The service looks again |
| News for the control thread | `accept_itself`, when `step` or `step_between` still has the same news for it. The second one is asked at the end of every turn, before `send_due`. It lets the news go before a message of an agent, a task or an app, never before one of the person, and never twice in a row while a message waits | nothing is sent. The news stays on its list |
| News of a pull request | `send_due`. It is queued together with what was seen, in one save, when the thread still watches the same one | nothing is queued or noted. The next look tells it |
| News of the agents that work for it on other computers | `tell_of_helpers`, which notes in one step that it was told and queues it for `send_due` | nothing is told or noted. After a stop it is told only when the person goes on |
| A move to another computer that was planned for the end of the turn | `claim`, when the move is still planned | nothing moves. The service looks again. After a stop that was taken or had no answer the thread stays here and says so |

**What one sender sends keeps its order.** A sender is an agent, a scheduled task, an app outside or another computer. While something of the same sender waits in the queue, its next message goes behind that, and it neither starts a turn nor joins one before it. When no turn runs, the queue then goes on with the first prompt that is free. That is so after the usage limit ended a turn, where a message starts a new turn as before, only the older one first. When what waits is held for the person, the later one waits as well, and the thread says so. It goes by itself as soon as the person sends or removes the one before it. Messages of different senders go past each other, and what the person sends has no such order. A message that waited before this rule was there has no sender written down, and an older version forgets it, so those can still be passed. A message that is in the queue counts as sent: when the older one then cannot start, the log says so, and a thread that would stay at its usage limit says that a message waits. `send_due` does that for everyone who asks it.

A new thread has nothing to hold back: a side chat, the work an agent hands to another one, a task with a new thread each time. An answer to an agent's tool call is no prompt.

## Who may take a hold away

**Whoever set a hold takes it away, or the person does. A turn that starts by itself takes away none.** So what the person stopped stays stopped, however many tasks and messages of other agents run in the thread in between. What is queued after the stop is not held and goes past it, unless something of the same sender is held there.

"The person goes on" means: they send a message, also one that waits for the end of the turn, press "Send now" or Resume, or choose to go on after a usage limit, now or at its reset. That takes the hold from everything that waits. One case differs: while a stop had no answer and the turn still runs, a message that waits for the end of the turn settles nothing, so it is held with the rest when the turn ends. Only one that goes into the turn, or "Send now", settles that stop.

| Hold | Set by | Taken away by |
|---|---|---|
| `rests` on a waiting prompt: it was queued when the thread was stopped | a stop that was taken or had no answer; shed not taking a prompt; the service stopping while a prompt was on its way | the person goes on |
| `by_hand` on a waiting prompt: the agent may have it already, or it was meant for another computer | the agent being gone with B open; shed saying that B did not get into the turn (`failed`); a move that did not happen | "Send now" or Resume on that prompt |
| `parked` on the thread: it neither moves nor goes on after a usage limit | a stop that was taken or had no answer | the person goes on, or plans a move |
| `left` on an agent elsewhere, and `rests` on what its thread still has to be told: nothing of it is told here | a stop that was taken or had no answer | the person goes on |
| `asked`: the marks of the stops that are meant for the turn | Stop, and the 2 minutes | a refusal, only its own; the end of the turn; a turn that the person begins; a message of the person that goes into the turn, or "Send now", unless an answer is still awaited |
| `going`: a move is planned | the person | a message of the person, also one that goes into the turn; "stay here"; the move itself. When it can't move, its words stay in the queue and a note says why |

`due` is no hold. It only says that the last turn ended in a way that lets the next prompt go. A prompt that only waits for an older one of its sender has no hold either. An older service wrote one hold for the whole thread, `halted`. It is read as `rests` on everything that waits, and so is a queue that such a service left without any sign of why it waits. A time that the person chose for going on after a usage limit still counts.

Each waiting prompt has a `key` that never changes while it waits. It is found again by that and never by its words or its place, so two with the same words are not mixed up, and an app that shows an older list never hits another message. A message that went out and comes back, because nobody knows whether it arrived, is a new entry with a new key. Whoever still asks for the old one hears that it is no longer waiting. With an older app or an older service only the place is known, and that counts then: when the queue changed meanwhile, the wrong message can be hit, as before.

**A scheduled task comes by itself.** One that would begin a turn while a stop is asked, or while a message looks for its place, is C and waits in the queue. One that is set to join joins the running turn as B, but not while a stop is asked: then it is C as well.

## The 2 minutes count only silence

They run only in state 5, while the service is connected to shed and the computer is awake. They start again with every sign that can bring word about B: a phase of the agent, its session, a change of account, a turn, the end of one, or word about another message. What shed's server measures by itself, such as memory, is no sign. Nor is the lane state: it changes every minute while background work runs.

| What shed does | What the service sees (shed 0.5.1) | The 2 minutes |
|---|---|---|
| Restarts the agent, for example after a stop | the end of the turn, `spawned`, `ready`, then the word about B | stand still from `spawned` to `ready`, and start again at each |
| Reads a long conversation again | nothing between `spawned` and `ready` | stand still for all of it |
| Changes the account | `account`, then the same as a restart | the same |
| Meets a usage limit | shed does not hold B. It starts it at once, or changes the account first. Then `new_turn` can come long before the turn of B | the same. B is open until its turn begins |
| Loses the connection to the service, or the service restarts | nothing | start again once shed is connected |
| Nothing, because the computer slept, however short | nothing | start again when it is awake |
| Hangs after the agent is ready | nothing | run |
| Hangs while the agent starts or reads its conversation | nothing after `spawned` | stand still: this looks the same as a long conversation. The thread stays "Working", and the person can press Stop. After 2 minutes a line in the thread says that it is still loading |

## Special cases

- **B is being handed over and shed has not confirmed it:** it counts as open. When shed refuses it, it goes back to where it came from. When shed does not answer, nobody knows, so it stays open.
- **A hit the usage limit or failed:** that is kept, and shown when the turn is over. When the turn of B begins, how that one ends counts. A limit that resets while B is open is remembered, and the thread goes on once.
- **The person presses Stop after A hit the usage limit:** the limit stays shown. When the stop is taken or has no answer, the thread does not go on by itself when the limit resets, only when the person says so.
- **shed says that the agent is gone, and no exit comes:** whoever finds that ends the turn: a stop, "Send now", a message sent into the turn, also when it goes away during an upload, and the 2 minutes. The message that found it goes first, then C.
- **The agent is gone before shed confirmed C:** the turn ends the way the agent did. When shed can't say whether the agent is gone, the service asks again.
- **Two messages that both came too late:** shed starts both turns one after the other. The thread is over when the last one has ended.
- **The agent is gone while B is still being handed over:** the next agent gets a terminal name that was never used, so a late B can't reach it.
- **Eight helpers:** an agent can have at most eight helpers start to work at once. What was promised before goes on beside them: a message that waited in the queue of a helper, and a helper that goes on after a usage limit.
- **The service restarts:** the state is saved, with the number of turns that still have to end, and the thread is still "Working", so it asks shed what happened meanwhile.
- **The timeline of a thread cannot be read for a moment:** what shed says is not taken then. The thread stands as before, and the service hears it again from shed. A stop that ends the turn stays asked then.
- **"Send now" on C:** while A runs, C joins it as a B. When A has ended and B is open, C goes first in the queue. The turn is not stopped in either case. An agent that takes no messages into a turn is stopped, and C goes next (#142).
- **An agent that does not state that it tells what became of a message** takes none into its turn. It waits as C.

## Why the service stops the agent

Only when the agent is gone is it certain that B can't come later and cross with C. shed answers within 30 seconds after the end of a turn (the page about steering in the docs of shed says so), so 2 minutes of silence mean that its bridge hangs. Right before the stop the service looks once more, and a sign that came meanwhile calls it off. The next prompt starts the agent again in the same conversation.

## Seen with real agents

On 27 December 2026 with shed 0.5.1, Claude (adapter 0.119.2) and Codex (2.13.0), in a shed server of its own. Both behaved the same.

| Case | What shed said |
|---|---|
| B while a command runs | `joined` within 0.02 s. No turn of its own, one end |
| B just too late | the end, then `new_turn` and the turn of B at once |
| B, then a stop | `joined`, then the end (`cancelled`) |
| A stop, then B | the end (`cancelled`), then `new_turn` and the turn of B |
| The agent is frozen, B1, a stop, B2 | after 5 s the end and `failed` for B1, then `spawned`, `ready` 1 to 2 s later, `new_turn` and the turn of B2 |

`failed` came after the end here, in the same moment. Every message got exactly one outcome.

Not seen, only read in the code of shed: a change of account, a usage limit, and a conversation that takes long to read.
