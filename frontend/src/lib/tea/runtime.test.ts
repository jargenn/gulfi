import { get } from "svelte/store";
import { describe, expect, it, vi } from "vite-plus/test";
import { createRuntime, noCmd, withCmd } from "./runtime";

type Model = { count: number; log: string[] };
type Msg = { type: "INC" } | { type: "LOADED"; value: number };
type Cmd = { type: "FETCH_INITIAL" } | { type: "LOG"; text: string };

describe("TEA runtime", () => {
  // ui[verify tea.runtime.lifecycle]
  it("runs init commands, updates model on dispatch, and cleans up on destroy", () => {
    const cleanup = vi.fn();
    const executed: Cmd[] = [];

    const runtime = createRuntime<Model, Msg, Cmd>({
      init: () => withCmd({ count: 0, log: [] }, { type: "FETCH_INITIAL" }),
      update: (model, msg) => {
        switch (msg.type) {
          case "INC":
            return withCmd(
              { ...model, count: model.count + 1 },
              { type: "LOG", text: `count=${model.count + 1}` },
            );
          case "LOADED":
            return noCmd({
              ...model,
              count: msg.value,
              log: [...model.log, `loaded=${msg.value}`],
            });
        }
      },
      execute: (cmd, dispatch) => {
        executed.push(cmd);
        if (cmd.type === "FETCH_INITIAL") {
          dispatch({ type: "LOADED", value: 10 });
          return cleanup;
        }
      },
    });

    expect(get(runtime.model)).toEqual({ count: 10, log: ["loaded=10"] });

    runtime.dispatch({ type: "INC" });
    expect(get(runtime.model).count).toBe(11);
    expect(executed).toEqual([{ type: "FETCH_INITIAL" }, { type: "LOG", text: "count=11" }]);

    runtime.destroy();
    expect(cleanup).toHaveBeenCalledTimes(1);

    // Dispatches after destroy are ignored
    runtime.dispatch({ type: "INC" });
    expect(get(runtime.model).count).toBe(11);
  });
});
