import { Effect as E, Option, Result, Exit, Cause, Schedule, Fiber, Ref, TxRef, Deferred, Queue,
  Semaphore, PubSub, Stream, Context, Layer, ExecutionPlan, Request, RequestResolver, Schema,
  Scope, Tracer, Metric, Duration, Logger } from "effect"

// Programs are local functions. Neither the browser nor the RPC adapter evaluates strings.
export const programs = [
  {
    id: "values",
    names: ["all","as","succeed","asVoid","void","undefined","succeedNone","succeedSome"],
    en: "Build plain and optional values",
    pt: "Crie valores simples e opcionais",
    group: "create",
    build: (n, note) => E.all([E.as(E.succeed(0), n), E.asVoid(E.succeed(n)), E.void,
      E.undefined, E.succeedNone, E.succeedSome(n)])
  },
  {
    id: "suspend",
    names: ["gen","suspend","sync","try","result","failSync","exit","die","option","fail"],
    en: "Separate failures from defects",
    pt: "Separe erros de defeitos",
    group: "create",
    build: (n, note) => E.gen(function* () {
      const value = yield* E.suspend(() => E.sync(() => n * 2))
      const parsed = yield* E.try(() => JSON.parse(String(n)))
      const expected = yield* E.result(E.failSync(() => "input"))
      const defect = yield* E.exit(E.die("defect"))
      const empty = yield* E.option(E.fail("missing"))
      return [value, parsed, expected, defect._tag, empty]
    })
  },
  {
    id: "nullable",
    names: ["all","fromNullishOr","fromOption","fromResult","asSome","succeed","transposeOption","catchNoSuchElement","head"],
    en: "Convert empty and optional inputs",
    pt: "Converta entradas ausentes e opcionais",
    group: "create",
    build: (n, note) => E.all([E.fromNullishOr(n), E.fromOption(Option.some(n)),
      E.fromResult(Result.succeed(n)), E.asSome(E.succeed(n)),
      E.transposeOption(Option.some(E.succeed(n))),
      E.catchNoSuchElement(E.head(E.succeed([])))])
  },
  {
    id: "callbacks",
    names: ["scoped","gen","effectify","callback","succeed","abortSignal","promise","tryPromise"],
    en: "Adapt callbacks and promises",
    pt: "Adapte callbacks e promises",
    group: "create",
    build: (n, note) => E.scoped(E.gen(function* () {
      const twice = E.effectify((x, done) => done(null, x * 2))
      const a = yield* twice(n)
      const b = yield* E.callback(resume => { resume(E.succeed(a + 1)) })
      const signal = yield* E.abortSignal
      const c = yield* E.promise(() => Promise.resolve(b))
      return yield* E.tryPromise(() => Promise.resolve(signal.aborted ? 0 : c))
    }))
  },
  {
    id: "compose",
    names: ["gen","succeed","map","flatMap","tap","sync","andThen","void","flatten","zip","zipWith"],
    en: "Sequence, observe and combine effects",
    pt: "Encadeie, observe e combine efeitos",
    group: "create",
    build: (n, note) => E.gen(function* () {
      const first = E.succeed(n).pipe(E.map(x => x + 1),
        E.flatMap(x => E.succeed(x * 2)), E.tap(x => E.sync(() => note(x))))
      const second = E.andThen(E.void, E.flatten(E.succeed(E.succeed(n))))
      return yield* E.zip(first, E.zipWith(first, second, (a,b) => a+b))
    })
  },
  {
    id: "eager",
    names: ["gen","mapEager","succeed","flatMapEager","mapErrorEager","fail","mapBothEager","catchEager","all","matchEager","matchEffect","matchCauseEager","matchCauseEffectEager"],
    en: "Compare eager transformations",
    pt: "Compare transformações imediatas",
    group: "create",
    build: (n, note) => E.gen(function* () {
      const x = E.mapEager(E.succeed(n), v => v + 1)
      const y = E.flatMapEager(x, v => E.succeed(v * 2))
      const f = E.mapErrorEager(E.fail(n), v => v + 1)
      const z = E.mapBothEager(E.catchEager(f, E.succeed),
        { onFailure: String, onSuccess: Number })
      const plain = { onFailure: () => -1, onSuccess: v => v }
      const fx = { onFailure: () => E.succeed(-1), onSuccess: E.succeed }
      return yield* E.all([E.matchEager(y, plain), E.matchEffect(z, fx),
        E.matchCauseEager(y, plain), E.matchCauseEffectEager(z, fx)])
    })
  },
  {
    id: "bindings",
    names: ["gen","fn","fnUntraced","fnUntracedEager","Do","bind","let","bindTo"],
    en: "Build reusable generators and named results",
    pt: "Crie geradores reutilizáveis e resultados nomeados",
    group: "create",
    build: (n, note) => E.gen(function* () {
      const double = E.fn("double")(function* (x) { return x * 2 })
      const plus = E.fnUntraced(function* (x) { return x + 1 })
      const half = E.fnUntracedEager(function* (x) { return x / 2 })
      const pair = yield* E.Do.pipe(E.bind("a", () => double(n)),
        E.bind("b", ({a}) => plus(a)), E.let("sum", ({a,b}) => a+b))
      return yield* E.bindTo(half(pair.sum), "mean")
    })
  },
  {
    id: "types",
    names: ["sync","succeed","satisfiesSuccessType","satisfiesErrorType","satisfiesServicesType","isEffect","TypeId","runSync"],
    en: "Check the effect marker and type constraints",
    pt: "Confira o identificador e as restrições de tipo",
    group: "create",
    build: (n, note) => E.sync(() => {
      const program = E.succeed(n).pipe(E.satisfiesSuccessType(),
        E.satisfiesErrorType(), E.satisfiesServicesType())
      return [E.isEffect(program), E.TypeId in program, E.runSync(program)]
    })
  },
  {
    id: "errors",
    names: ["gen","fail","succeed","all","catch","catchIf","catchTag","catchTags","catchDefect","die","catchCause","catchCauseIf"],
    en: "Dispatch failures, tags and defects",
    pt: "Trate falhas, etiquetas e defeitos",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const failure = E.fail({ _tag: "Gap", amount: n })
      const use = e => E.succeed(e.amount + 1)
      const fallback = () => E.succeed(0)
      return yield* E.all([E.catch(failure, use), E.catchIf(failure, () => true, use),
        E.catchTag(failure,"Gap",use), E.catchTags(failure, { Gap: use }),
        E.catchDefect(E.die(n), fallback), E.catchCause(failure, fallback),
        E.catchCauseIf(failure, () => true, fallback)])
    })
  },
  {
    id: "reasons",
    names: ["gen","fail","succeed","all","catchReason","catchReasons","catch","unwrapReason"],
    en: "Dispatch nested error reasons",
    pt: "Trate causas internas de uma falha",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const failed = E.fail({ _tag: "Network", reason: { _tag: "Busy", retry: n } })
      const recover = reason => E.succeed(reason.retry)
      return yield* E.all([E.catchReason(failed, "Network", "Busy", recover),
        E.catchReasons(failed, "Network", { Busy: recover }),
        E.catch(E.unwrapReason(failed, "Network"), recover)])
    })
  },
  {
    id: "match",
    names: ["gen","fail","succeed","all","match","mapError","matchEffect","mapBoth","matchCause","matchCauseEffect"],
    en: "Map and match both branches",
    pt: "Transforme e combine os dois resultados",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const x = n % 2 ? E.fail(n) : E.succeed(n)
      const plain = { onFailure: () => -1, onSuccess: v => v + 1 }
      const fx = { onFailure: () => E.succeed(-1), onSuccess: E.succeed }
      return yield* E.all([E.match(E.mapError(x, String), plain),
        E.matchEffect(E.mapBoth(x, plain), fx),
        E.matchCause(x, plain), E.matchCauseEffect(x, fx)])
    })
  },
  {
    id: "tap",
    names: ["gen","sync","fail","ignore","tapErrorTag","tapError","ignoreCause","tapCause","tapDefect","die"],
    en: "Observe errors without changing their type",
    pt: "Observe falhas sem mudar o tipo",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const report = label => () => E.sync(() => note(label))
      const x = E.fail({ _tag:"Invalid", value:n })
      yield* E.ignore(E.tapErrorTag(E.tapError(x,report("error")),"Invalid",report("tag")))
      yield* E.ignoreCause(E.tapCause(E.tapDefect(E.die(n),report("defect")),report("cause")))
      return n
    })
  },
  {
    id: "recover",
    names: ["gen","all","flip","failCause","orElseSucceed","failCauseSync","isFailure","sandbox","orDie","fail","isSuccess","succeed"],
    en: "Turn a failure into a value and inspect its cause",
    pt: "Converta falhas em valores e inspecione a causa",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const cause = Cause.fail(n)
      return yield* E.all([E.flip(E.failCause(cause)),
        E.orElseSucceed(E.failCauseSync(() => cause), () => n + 1),
        E.isFailure(E.sandbox(E.orDie(E.fail(n)))), E.isSuccess(E.succeed(n))])
    })
  },
  {
    id: "conditions",
    names: ["gen","filterOrFail","succeed","filterOrElse","firstSuccessOf","when","sync"],
    en: "Select the first valid alternative",
    pt: "Selecione a primeira alternativa válida",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const test = x => x >= 5
      const a = E.filterOrFail(E.succeed(n),test,() => "small")
      const b = E.filterOrElse(E.succeed(n),test,() => E.succeed(5))
      const selected = yield* E.firstSuccessOf([a,b])
      yield* E.when(E.sync(() => note("fallback")), E.succeed(n < 5))
      return selected
    })
  },
  {
    id: "filters",
    names: ["gen","sync","fail","tapCauseFilter","onErrorFilter","onExitFilter","all","catchFilter","succeed","catchCauseFilter"],
    en: "Recover with a typed filter",
    pt: "Recupere falhas com um filtro tipado",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const any = x => Result.succeed(x)
      const observe = () => E.sync(() => note(n))
      const failed = E.fail(n).pipe(E.tapCauseFilter(any, observe),
        E.onErrorFilter(any, observe), E.onExitFilter(any, observe))
      return yield* E.all([E.catchFilter(failed,any,E.succeed),
        E.catchCauseFilter(failed,any,() => E.succeed(0))])
    })
  },
  {
    id: "partition",
    names: ["gen","fail","succeed","forEach","filter","partition","result","validate","reduce"],
    en: "Separate valid readings and accumulate errors",
    pt: "Separe leituras e acumule os erros",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const xs = [n, n + 1, n + 2]
      const check = x => x % 2 ? E.fail(x) : E.succeed(x)
      const squares = yield* E.forEach(xs,x => E.succeed(x * x),{concurrency:2})
      const even = yield* E.filter(xs,x => E.succeed(x % 2 === 0))
      const parts = yield* E.partition(xs,check)
      const valid = yield* E.result(E.validate(xs,check))
      const sum = yield* E.reduce(xs,() => 0,(sum,x) => E.succeed(sum+x))
      return { squares, even, parts, valid, sum }
    })
  },
  {
    id: "selection",
    names: ["gen","all","filterMap","filterMapEffect","succeed","filterMapOrElse","result","filterMapOrFail","findFirst","findFirstFilter"],
    en: "Filter, map and search a collection",
    pt: "Filtre, transforme e pesquise uma coleção",
    group: "errors",
    build: (n, note) => E.gen(function* () {
      const xs = [n, n + 1, n + 2]
      const even = x => x % 2 ? Result.fail(x) : Result.succeed(x * 2)
      return yield* E.all([E.filterMap(xs,even),
        E.filterMapEffect(xs,x => E.succeed(even(x))),
        E.filterMapOrElse(E.succeed(n),even,() => E.succeed(0)),
        E.result(E.filterMapOrFail(E.succeed(n), even, () => "odd")),
        E.findFirst(xs, x => E.succeed(x % 2 === 0)), E.findFirstFilter(xs,x => E.succeed(even(x)))])
    })
  },
  {
    id: "race",
    names: ["gen","delay","succeed","sleep","all","race","raceAll","raceFirst","raceAllFirst","timeout","timeoutOption","never","timeoutOrElse"],
    en: "Race timers and enforce deadlines",
    pt: "Dispute temporizadores e limite prazos",
    group: "time",
    build: (n, note) => E.gen(function* () {
      const a = E.delay(E.succeed(n), 8)
      const b = E.delay(E.succeed(n + 1), 35)
      yield* E.sleep(5)
      return yield* E.all([E.race(a,b), E.raceAll([b,a]), E.raceFirst(a,b),
        E.raceAllFirst([b,a]), E.timeout(a,500), E.timeoutOption(E.never,15),
        E.timeoutOrElse(E.never,{ duration:20, orElse:() => E.succeed(-1) })])
    })
  },
  {
    id: "retry",
    names: ["gen","suspend","fail","succeed","retry","eventually","retryOrElse"],
    en: "Recover a transient failure and exhaust a schedule",
    pt: "Recupere uma falha transitória e esgote uma política",
    group: "time",
    build: (n, note) => E.gen(function* () {
      let count = 0
      const read = E.suspend(() => ++count < 3 ? E.fail(count) : E.succeed(n))
      const value = yield* E.retry(read,Schedule.recurs(2))
      count = 0
      const again = yield* E.eventually(read)
      const fallback = yield* E.retryOrElse(E.fail("offline"),Schedule.recurs(1),
        () => E.succeed(0))
      return [value,again,fallback]
    })
  },
  {
    id: "loops",
    names: ["gen","sync","repeat","repeatOrElse","succeed","schedule","scheduleFrom","all","replicate","replicateEffect","whileLoop"],
    en: "Repeat with a bounded schedule",
    pt: "Repita com agendamento limitado",
    group: "time",
    build: (n, note) => E.gen(function* () {
      let i = 0
      const tick = E.sync(() => ++i)
      yield* E.repeat(tick,Schedule.recurs(2))
      yield* E.repeatOrElse(tick,Schedule.recurs(1),() => E.succeed(0))
      yield* E.schedule(tick,Schedule.recurs(1))
      yield* E.scheduleFrom(tick,0,Schedule.recurs(1))
      yield* E.all(E.replicate(tick,2))
      yield* E.replicateEffect(tick,2)
      yield* E.whileLoop({while:() => i < n, body:() => tick, step:note})
      return i
    })
  },
  {
    id: "ttl",
    names: ["gen","sync","cached","cachedWithTTL","cachedInvalidateWithTTL","all"],
    en: "Memoize and invalidate one computation",
    pt: "Guarde um resultado em cache e invalide-o",
    group: "time",
    build: (n, note) => E.gen(function* () {
      let calls = n
      const read = E.sync(() => ++calls)
      const once = yield* E.cached(read)
      const ttl = yield* E.cachedWithTTL(read, "1 second")
      const [load,clear] = yield* E.cachedInvalidateWithTTL(read,"1 second")
      const a = yield* E.all([once,once,ttl,ttl,load,load])
      yield* clear
      return [...a,yield* load]
    })
  },
  {
    id: "clock",
    names: ["gen","yieldNow","yieldNowWith","timed","sleep","clockWith"],
    en: "Measure elapsed time and yield execution",
    pt: "Meça o tempo e ceda a execução",
    group: "time",
    build: (n, note) => E.gen(function* () {
      yield* E.yieldNow
      yield* E.yieldNowWith(1)
      const [duration] = yield* E.timed(E.sleep(n))
      const now = yield* E.clockWith(clock => clock.currentTimeMillis)
      return {ms:Duration.toMillis(duration),now}
    })
  },
  {
    id: "fork",
    names: ["scoped","awaitAllChildren","gen","fiber","fiberId","withFiber","succeed","withFiberSucceed","scope","forkChild","forkDetach","forkScoped","forkIn","forEach"],
    en: "Join child and scoped fibers",
    pt: "Aguarde fibras filhas e vinculadas ao escopo",
    group: "concurrency",
    build: (n, note) => E.scoped(E.awaitAllChildren(E.gen(function* () {
      const parent = yield* E.fiber
      const id = yield* E.fiberId
      const here = yield* E.withFiber(f => E.succeed(f === parent))
      const same = yield* E.withFiberSucceed(f => f.id === id)
      const scope = yield* E.scope
      const jobs = [yield* E.forkChild(E.succeed(n)),yield* E.forkDetach(E.succeed(n+1)),
        yield* E.forkScoped(E.succeed(n+2)),yield* E.forkIn(E.succeed(n+3),scope)]
      return [here,same,yield* E.forEach(jobs,Fiber.join)]
    })))
  },
  {
    id: "cancel",
    names: ["gen","forever","sleep","interruptible","onInterrupt","sync","forkChild","interruptibleMask","void","uninterruptibleMask","uninterruptible","exit","interrupt"],
    en: "Interrupt a loop and run its finalizer",
    pt: "Interrompa um laço e execute a limpeza",
    group: "concurrency",
    build: (n, note) => E.gen(function* () {
      const task = E.forever(E.sleep(n+1)).pipe(
        E.interruptible, E.onInterrupt(() => E.sync(() => note("stop"))))
      const child = yield* E.forkChild(task)
      yield* E.sleep(10)
      yield* Fiber.interrupt(child)
      yield* E.interruptibleMask(restore => restore(E.void))
      yield* E.uninterruptibleMask(restore => restore(E.void))
      yield* E.uninterruptible(E.sync(() => note("safe")))
      return (yield* E.exit(E.interrupt))._tag
    })
  },
  {
    id: "state",
    names: ["gen","tx","txRetry","service","Transaction","forkChild","sleep"],
    en: "Commit transactional state after a retry",
    pt: "Confirme uma transação após nova tentativa",
    group: "concurrency",
    build: (n, note) => E.gen(function* () {
      const ref = yield* TxRef.make(0)
      const wait = E.tx(E.gen(function* () {
        const current = yield* TxRef.get(ref)
        if (current === 0) return yield* E.txRetry
        const tx = yield* E.service(E.Transaction)
        return [current,Boolean(tx)]
      }))
      const reader = yield* E.forkChild(wait)
      yield* E.sleep(8)
      yield* E.tx(TxRef.set(ref,n))
      return yield* Fiber.join(reader)
    })
  },
  {
    id: "stream",
    names: ["gen","forEach"],
    en: "Stream, transform and collect a bounded queue",
    pt: "Transforme um fluxo e leia uma fila limitada",
    group: "concurrency",
    build: (n, note) => E.gen(function* () {
      const queue = yield* Queue.bounded(3)
      const xs = yield* Stream.make(n,n+1,n+2).pipe(Stream.map(x => x*2),Stream.runCollect)
      yield* E.forEach(xs,x => Queue.offer(queue,x))
      const items = yield* Queue.takeAll(queue)
      yield* Queue.shutdown(queue)
      return Array.from(items)
    })
  },
  {
    id: "deferred",
    names: ["gen","forkChild"],
    en: "Coordinate a producer and a consumer",
    pt: "Coordene um produtor e um consumidor",
    group: "concurrency",
    build: (n, note) => E.gen(function* () {
      const gate = yield* Deferred.make()
      const ref = yield* Ref.make(n)
      const lock = yield* Semaphore.make(1)
      const producer = yield* E.forkChild(lock.withPermits(1)(E.gen(function* () {
        yield* Ref.update(ref,x => x+1)
        yield* Deferred.succeed(gate,yield* Ref.get(ref))
      })))
      const value = yield* Deferred.await(gate)
      yield* Fiber.join(producer)
      return value
    })
  },
  {
    id: "pubsub",
    names: ["scoped","gen","all"],
    en: "Broadcast to two independent subscribers",
    pt: "Publique para dois assinantes independentes",
    group: "concurrency",
    build: (n, note) => E.scoped(E.gen(function* () {
      const bus = yield* PubSub.bounded(2)
      const a = yield* PubSub.subscribe(bus)
      const b = yield* PubSub.subscribe(bus)
      yield* PubSub.publish(bus,n)
      return yield* E.all([PubSub.take(a),PubSub.take(b)])
    }))
  },
  {
    id: "release",
    names: ["scopedWith","gen","sync","addFinalizer","acquireRelease","succeed","acquireUseRelease","ensuring","provideService"],
    en: "Close resources in reverse order",
    pt: "Feche recursos em ordem inversa",
    group: "scope",
    build: (n, note) => E.scopedWith(scope => E.gen(function* () {
      const close = label => E.sync(() => note(label))
      yield* E.addFinalizer(() => close("scope"))
      const resource = yield* E.acquireRelease(E.succeed(n),() => close("release"))
      const use = E.acquireUseRelease(E.succeed(resource),
        x => E.succeed(x + 1), () => close("inner"))
      return yield* E.ensuring(use,close("ensuring"))
    }).pipe(E.provideService(Scope.Scope,scope)))
  },
  {
    id: "disposable",
    names: ["scoped","gen","acquireDisposable","succeed"],
    en: "Dispose a resource on scope exit",
    pt: "Descarte um recurso ao encerrar o escopo",
    group: "scope",
    build: (n, note) => E.scoped(E.gen(function* () {
      const handle = yield* E.acquireDisposable(E.succeed({
        value:n, [Symbol.dispose]() { note("disposed") }
      }))
      return handle.value
    }))
  },
  {
    id: "finalizers",
    names: ["result","fail","tapCauseIf","sync","onError","onErrorIf","onExit","onExitIf","onExitPrimitive"],
    en: "Observe cleanup after a failure",
    pt: "Observe a limpeza após uma falha",
    group: "scope",
    build: (n, note) => E.result(E.fail(n).pipe(
      E.tapCauseIf(() => true, () => E.sync(() => note("cause"))),
      E.onError(() => E.sync(() => note("error"))),
      E.onErrorIf(() => n > 3, () => E.sync(() => note("n > 3"))),
      E.onExit(x => E.sync(() => note(x._tag))),
      E.onExitIf(Exit.isFailure, () => E.sync(() => note("failure"))),
      x => E.onExitPrimitive(x, () => E.sync(() => note("exit")))
    ))
  },
  {
    id: "services",
    names: ["gen","service","scoped","updateServiceScoped","context","all","provide","provideContext","provideService","provideServiceEffect","succeed","updateContext","setContext","updateService","serviceOption","contextWith"],
    en: "Provide services, override them and restore the scope",
    pt: "Injete serviços e restaure o escopo após uma alteração",
    group: "scope",
    build: (n, note) => E.gen(function* () {
      const Key = Context.Service("lab/Price")
      const ctx = Context.make(Key,n)
      const read = E.service(Key)
      const layer = Layer.succeed(Key,n)
      const scoped = E.scoped(E.gen(function* () {
        yield* E.updateServiceScoped(Key,x => x+4)
        return yield* read
      }))
      const base = yield* E.context()
      return yield* E.all([E.provide(read, layer), E.provideContext(read,ctx),
        E.provideService(read,Key,n+1), E.provideServiceEffect(read,Key,E.succeed(n+2)),
        E.updateContext(read,() => ctx),E.setContext(read,ctx),
        E.provide(E.updateService(read,Key,x => x+3),layer),
        E.provideContext(scoped,ctx), E.serviceOption(Key),
        E.contextWith(() => E.succeed(Context.getOption(base,Key)))])
    })
  },
  {
    id: "plan",
    names: ["suspend","withExecutionPlan","service"],
    en: "Provide a service using an execution plan",
    pt: "Forneça um serviço por um plano de execução",
    group: "scope",
    build: (n, note) => E.suspend(() => {
      const Id = Context.Service("lab/Id")
      const plan = ExecutionPlan.make({provide:Layer.succeed(Id,n)})
      return E.withExecutionPlan(E.service(Id),plan)
    })
  },
  {
    id: "resolver",
    names: ["gen","request","context","callback","requestUnsafe","sync"],
    en: "Resolve a request using both request interfaces",
    pt: "Resolva uma requisição pelas duas interfaces",
    group: "scope",
    build: (n, note) => E.gen(function* () {
      const Read = Request.tagged("Read")
      const resolver = RequestResolver.fromFunction(entry => entry.request.id * 2)
      const a = yield* E.request(Read({id:n}),resolver)
      const context = yield* E.context()
      const b = yield* E.callback(resume => {
        const cancel = E.requestUnsafe(Read({id:n+1}),{resolver,context,onExit:resume})
        return E.sync(() => cancel())
      })
      return [a,b]
    })
  },
  {
    id: "schema",
    names: ["suspend","try"],
    en: "Check a record against a schema",
    pt: "Verifique um registro com um schema",
    group: "scope",
    build: (n, note) => E.suspend(() => {
      const Item = Schema.Struct({qty:Schema.Number, name:Schema.String})
      const decode = Schema.decodeUnknownSync(Item)
      return E.try(() => decode({qty:n,name:"Mikasa"}))
    })
  },
  {
    id: "sync",
    names: ["sync","succeed","runSync","runSyncWith","runSyncExit","runSyncExitWith","fail"],
    en: "Compare immediate runners and exits",
    pt: "Compare execução síncrona e resultados",
    group: "runtime",
    build: (n, note) => E.sync(() => {
      const ctx = Context.empty()
      const task = E.succeed(n)
      return [E.runSync(task),E.runSyncWith(ctx)(task),
        E.runSyncExit(task)._tag,E.runSyncExitWith(ctx)(E.fail(n))._tag]
    })
  },
  {
    id: "promises",
    names: ["promise","succeed","runPromise","runPromiseWith","runPromiseExit","runPromiseExitWith","fail"],
    en: "Compare asynchronous runners and exits",
    pt: "Compare execução assíncrona e resultados",
    group: "runtime",
    build: (n, note) => E.promise(async () => {
      const ctx = Context.empty()
      const task = E.succeed(n)
      return [await E.runPromise(task),await E.runPromiseWith(ctx)(task),
        (await E.runPromiseExit(task))._tag,(await E.runPromiseExitWith(ctx)(E.fail(n)))._tag]
    })
  },
  {
    id: "runners",
    names: ["gen","succeed","runFork","runForkWith","callback","sync","all","runCallback","runCallbackWith"],
    en: "Join fibers and resume callbacks",
    pt: "Aguarde fibras e retome callbacks",
    group: "runtime",
    build: (n, note) => E.gen(function* () {
      const ctx = Context.empty()
      const task = E.succeed(n)
      const a = E.runFork(task)
      const b = E.runForkWith(ctx)(task)
      const callback = run => E.callback(resume => {
        const cancel = run(task,{onExit:resume})
        return E.sync(() => cancel())
      })
      return yield* E.all([Fiber.join(a),Fiber.join(b),callback(E.runCallback),
        callback(E.runCallbackWith(ctx))])
    })
  },
  {
    id: "supervise",
    names: ["withSupervisor","gen","forkChild","delay","succeed"],
    en: "Track a child fiber from start to finish",
    pt: "Observe uma fibra filha do início ao fim",
    group: "runtime",
    build: (n, note) => E.withSupervisor(E.gen(function* () {
      const child = yield* E.forkChild(E.delay(E.succeed(n),10))
      return yield* Fiber.join(child)
    }),{onStart:() => note("start"),onEnd:() => note("end"),
      onBlock:() => {},onUnblock:() => {},onResume:() => {},onSuspend:() => {}})
  },
  {
    id: "logs",
    names: ["scoped","gen","annotateLogsScoped","log","logTrace","logDebug","logInfo","logWarning","logError","logFatal","logWithLevel","withLogger","annotateLogs","withLogSpan","provideService"],
    en: "Route structured messages to a local logger",
    pt: "Encaminhe mensagens estruturadas ao logger local",
    group: "runtime",
    build: (n, note) => E.scoped(E.gen(function* () {
      yield* E.annotateLogsScoped({sample:n})
      yield* E.log("start")
      yield* E.logTrace("trace")
      yield* E.logDebug("debug")
      yield* E.logInfo("info")
      yield* E.logWarning("warning")
      yield* E.logError("error")
      yield* E.logFatal("fatal")
      yield* E.logWithLevel("Info")("finish")
      return n
    })).pipe(E.withLogger(Logger.make(o => note(o.logLevel))),
      E.annotateLogs({lab:true}), E.withLogSpan("sample"),
      E.provideService(Logger.CurrentLoggers,new Set()))
  },
  {
    id: "tracing",
    names: ["scoped","gen","tracer","makeSpanScoped","makeSpan","annotateCurrentSpan","withSpan","currentSpan","currentParentSpan","spanAnnotations","spanLinks","withSpanScoped","withParentSpan","linkSpans","annotateSpans","useSpan","sync","withTracer","withTracerEnabled","withTracerTiming"],
    en: "Read a trace, its parent and its links",
    pt: "Inspecione um rastreamento, o pai e seus vínculos",
    group: "runtime",
    build: (n, note) => E.scoped(E.gen(function* () {
      const tracer = yield* E.tracer
      const root = yield* E.makeSpanScoped("root")
      const span = yield* E.makeSpan("sample")
      yield* E.annotateCurrentSpan("n",n).pipe(E.withSpan("annotate"))
      const inspect = E.gen(function* () {
        const current = yield* E.currentSpan
        const parent = yield* E.currentParentSpan
        const annotations = yield* E.spanAnnotations
        const links = yield* E.spanLinks
        return [current.name,parent.name,annotations,links.length,Boolean(tracer)]
      })
      const result = yield* inspect.pipe(E.withSpanScoped("child"),
        E.withParentSpan(root),E.linkSpans(span),E.annotateSpans({sample:n}))
      yield* E.useSpan("complete",s => E.sync(() => note(s.name)))
      span.end(BigInt(Date.now())*1000000n,Exit.succeed(n))
      return result
    })).pipe(E.withTracer(Tracer.nativeTracer),E.withTracerEnabled(true),E.withTracerTiming(true))
  },
  {
    id: "metrics",
    names: ["gen","succeed","track","trackDuration","trackSuccesses","withErrorReporting","ignore","trackErrors","fail","ignoreCause","trackDefects","die"],
    en: "Count outcomes and measure elapsed time",
    pt: "Conte os resultados e meça a duração",
    group: "runtime",
    build: (n, note) => E.gen(function* () {
      const count = Metric.counter("lab.calls")
      const begin = yield* Metric.value(count)
      const clock = Metric.timer("lab.duration")
      const task = E.succeed(n).pipe(E.track(count,() => 1),E.trackDuration(clock),
        E.trackSuccesses(count,() => 1), E.withErrorReporting)
      yield* task
      yield* E.ignore(E.trackErrors(E.fail(n),count,() => 1))
      yield* E.ignoreCause(E.trackDefects(E.die(n),count,() => 1))
      return (yield* Metric.value(count)).count - begin.count
    })
  }
]

export const catalog = programs.map(({ build, ...meta }) => ({
  ...meta, source: typeof __sources === "undefined" ? build.toString().split("=> ").slice(1).join("=> ").replace(/\n    /g, "\n") : __sources[meta.id]
}))

export async function run(id, n = 4, signal) {
  if (!Number.isSafeInteger(n) || n < 1 || n > 50) throw new RangeError("Use an integer from 1 to 50")
  const sample = programs.find(item => item.id === id)
  if (!sample) throw new RangeError("Unknown example")
  const events = []
  const note = value => { if (events.length < 64) events.push(value) }
  const task = E.suspend(() => sample.build(n, note))
  const outcome = await E.runPromiseExit(E.timeout(task, 3000), { signal })
  return Exit.isSuccess(outcome)
    ? { ok: true, value: outcome.value, events }
    : { ok: false, error: Cause.pretty(outcome.cause), events }
}

export async function runChecked(id, n) {
  const result = await run(id, n)
  if (!result.ok) throw new Error(result.error)
  return result
}
