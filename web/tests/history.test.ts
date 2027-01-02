import "fake-indexeddb/auto";
import { beforeEach, describe, expect, it } from "vitest";
import {
  createSession,
  deleteGoal,
  deleteSession,
  listGoals,
  listMessages,
  listSessions,
  newGoal,
  newMessage,
  saveGoal,
  saveMessage,
  titleFor,
  updateSession,
} from "../src/lib/history";

describe("chat history store", () => {
  beforeEach(async () => {
    for (const session of await listSessions()) await deleteSession(session.id);
    for (const goal of await listGoals()) await deleteGoal(goal.id);
  });

  it("keeps sessions, messages and ordering without a sign-in", async () => {
    const session = await createSession("coding", "First task");
    expect(session.title).toBe("First task");

    await saveMessage(newMessage(session.id, "user", "coding", "hello"));
    const assistant = newMessage(session.id, "assistant", "coding", "");
    await saveMessage({ ...assistant, content: "hi", streaming: false });

    const messages = await listMessages(session.id);
    expect(messages.map((message) => message.content)).toEqual(["hello", "hi"]);

    const updated = await updateSession(session.id, {
      preview: "hi",
      messageCount: 2,
    });
    expect(updated?.messageCount).toBe(2);
    const [listed] = await listSessions();
    expect(listed.id).toBe(session.id);
  });

  it("deletes a session together with its messages", async () => {
    const session = await createSession("chat");
    await saveMessage(newMessage(session.id, "user", "chat", "gone soon"));
    await deleteSession(session.id);
    expect(await listSessions()).toHaveLength(0);
    expect(await listMessages(session.id)).toHaveLength(0);
  });

  it("stores goals independently of sessions", async () => {
    const goal = await saveGoal(newGoal("Ship Axo phase one"));
    expect((await listGoals())[0].title).toBe("Ship Axo phase one");
    await deleteGoal(goal.id);
    expect(await listGoals()).toHaveLength(0);
  });

  it("derives a short title from the first message", () => {
    expect(titleFor("  Ship   the\nfirst phase ")).toBe("Ship the first phase");
    expect(titleFor("")).toBe("New conversation");
    expect(titleFor("x".repeat(90)).endsWith("…")).toBe(true);
  });
});
