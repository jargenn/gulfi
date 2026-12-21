import { type Readable, writable } from "svelte/store";

export type UpdateResult<Model, Cmd> = readonly [Model, readonly Cmd[]];

export type Dispatch<Msg> = (msg: Msg) => void;

export type Cleanup = () => void;

export interface TeaProgram<Model, Msg, Cmd> {
  init: () => UpdateResult<Model, Cmd>;
  update: (model: Model, msg: Msg) => UpdateResult<Model, Cmd>;
  execute: (cmd: Cmd, dispatch: Dispatch<Msg>) => Cleanup | void;
}

export interface TeaRuntime<Model, Msg> {
  model: Readable<Model>;
  dispatch: Dispatch<Msg>;
  destroy: () => void;
}

export function noCmd<Model, Cmd>(model: Model): UpdateResult<Model, Cmd> {
  return [model, []] as const;
}

export function withCmd<Model, Cmd>(model: Model, ...cmds: Cmd[]): UpdateResult<Model, Cmd> {
  return [model, cmds] as const;
}

// ui[impl tea.runtime.lifecycle]
export function createRuntime<Model, Msg, Cmd>(
  program: TeaProgram<Model, Msg, Cmd>,
): TeaRuntime<Model, Msg> {
  const [initialModel, initialCmds] = program.init();
  let current = initialModel;
  let destroyed = false;
  const cleanups = new Set<Cleanup>();

  const store = writable<Model>(current);

  function runCmds(cmds: readonly Cmd[]) {
    for (const cmd of cmds) {
      if (destroyed) return;
      const cleanup = program.execute(cmd, dispatch);
      if (typeof cleanup === "function") {
        cleanups.add(cleanup);
      }
    }
  }

  function dispatch(msg: Msg) {
    if (destroyed) return;
    const [nextModel, cmds] = program.update(current, msg);
    current = nextModel;
    store.set(current);
    runCmds(cmds);
  }

  function destroy() {
    if (destroyed) return;
    destroyed = true;
    for (const cleanup of cleanups) {
      cleanup();
    }
    cleanups.clear();
  }

  runCmds(initialCmds);

  return {
    model: { subscribe: store.subscribe },
    dispatch,
    destroy,
  };
}
