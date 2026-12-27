// Node / Bun / Deno adapter. Only explicitly registered programs can be called.
import * as Library from "effect"
const {Effect, Exit, Cause} = Library

export function expose(programs, timeout = 3000) {
  if (!Number.isSafeInteger(timeout) || timeout < 1 || timeout > 60000) throw new RangeError("timeout")
  const registry = new Map(Object.entries(programs))
  return async (name, ...args) => {
    if (!registry.has(name)) throw new RangeError("Unknown program")
    const task = Effect.suspend(() => registry.get(name)(Library, ...args))
    const exit = await Effect.runPromiseExit(Effect.timeout(task, timeout))
    if (Exit.isFailure(exit)) throw new Error(Cause.pretty(exit.cause))
    return exit.value
  }
}

export const execute = expose({
  doubled: ({ Effect }, n) => Effect.map(Effect.succeed(n), x => x * 2),
  sum: ({ Effect, Stream }, values) =>
    Stream.fromIterable(values).pipe(Stream.runCollect, Effect.map(xs => xs.reduce((a,b) => a+b,0)))
})
