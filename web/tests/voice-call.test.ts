import { describe, expect, it } from "vitest";
import { idleCall, reduceCall, type CallEvent, type CallState } from "../src/lib/voice-call";

const run = (events: CallEvent[], from: CallState = idleCall) =>
  events.reduce((state, event) => reduceCall(state, event), from);

describe("voice call", () => {
  it("dials, rings and connects", () => {
    expect(run([{ type: "dial" }]).phase).toBe("dialing");
    expect(run([{ type: "dial" }, { type: "ring" }]).phase).toBe("ringing");
    const connected = run([{ type: "dial" }, { type: "ring" }, { type: "connect" }]);
    expect(connected.phase).toBe("connected");
    expect(connected.direction).toBe("outgoing");
    expect(connected.seconds).toBe(0);
  });

  it("counts the call only while connected", () => {
    const dialing = run([{ type: "dial" }, { type: "tick" }]);
    expect(dialing.seconds).toBe(0);
    const connected = run([{ type: "dial" }, { type: "connect" }, { type: "tick" }, { type: "tick" }]);
    expect(connected.seconds).toBe(2);
  });

  it("answers an incoming call from Axo", () => {
    const incoming = run([{ type: "incoming", reason: "Pengingat Jadwal", title: "Rapat" }]);
    expect(incoming.phase).toBe("incoming");
    expect(incoming.direction).toBe("incoming");
    expect(incoming.title).toBe("Rapat");
    expect(reduceCall(incoming, { type: "accept" }).phase).toBe("connected");
    expect(reduceCall(incoming, { type: "reject" })).toEqual(idleCall);
    expect(reduceCall(incoming, { type: "remind" })).toEqual(idleCall);
  });

  it("ignores a second call while one is live", () => {
    const connected = run([{ type: "dial" }, { type: "connect" }]);
    expect(reduceCall(connected, { type: "dial" })).toBe(connected);
    expect(reduceCall(connected, { type: "incoming", reason: "x" })).toBe(connected);
  });

  it("keeps the duration when the call ends, then dismisses", () => {
    const ended = run([{ type: "dial" }, { type: "connect" }, { type: "tick" }, { type: "end" }]);
    expect(ended.phase).toBe("ended");
    expect(ended.seconds).toBe(1);
    expect(reduceCall(ended, { type: "dismiss" })).toEqual(idleCall);
  });

  it("minimises and restores only during a call", () => {
    const connected = run([{ type: "dial" }, { type: "connect" }]);
    const minimized = reduceCall(connected, { type: "minimize" });
    expect(minimized.minimized).toBe(true);
    expect(reduceCall(minimized, { type: "restore" }).minimized).toBe(false);
    expect(reduceCall(run([{ type: "dial" }]), { type: "minimize" }).minimized).toBe(false);
  });

  it("toggles mute and captions, and tracks the spoken line", () => {
    const connected = run([{ type: "dial" }, { type: "connect" }]);
    expect(reduceCall(connected, { type: "toggleMute" }).muted).toBe(true);
    expect(reduceCall(connected, { type: "toggleCaptions" }).captions).toBe(false);
    const spoken = reduceCall(connected, { type: "reply", text: "Halo" });
    expect(spoken.lastReply).toBe("Halo");
    expect(spoken.caption).toBe("Halo");
  });

  it("follows the activity of the model", () => {
    const connected = run([{ type: "dial" }, { type: "connect" }]);
    expect(reduceCall(connected, { type: "activity", activity: "thinking" }).activity).toBe("thinking");
    expect(
      reduceCall(connected, { type: "activity", activity: "speaking" }).activity,
    ).toBe("speaking");
  });
});
