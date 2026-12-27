// Native Rust counterpart of Astra's statically specialized Fx call graphs.
// The lifetime keeps borrowed captures alive without requiring 'static.
pub struct Fx;
pub struct FxPlan<'a, A, E, R> {
    run: std::rc::Rc<dyn Fn(R) -> Result<A, E> + 'a>,
}
impl Fx {
    pub fn make<'a, A, E, R>(f: impl Fn(R) -> Result<A, E> + 'a) -> FxPlan<'a, A, E, R> {
        FxPlan {
            run: std::rc::Rc::new(f),
        }
    }
    pub fn access<'a, A, E, R>(f: impl Fn(R) -> A + 'a) -> FxPlan<'a, A, E, R> {
        Fx::make(move |r| Ok(f(r)))
    }
    pub fn succeed<'a, A: Clone + 'a, E, R>(v: A) -> FxPlan<'a, A, E, R> {
        Fx::make(move |_| Ok(v.clone()))
    }
    pub fn fail<'a, A, E: Clone + 'a, R>(e: E) -> FxPlan<'a, A, E, R> {
        Fx::make(move |_| Err(e.clone()))
    }
    pub fn apply<A, B>(value: A, f: impl FnOnce(A) -> B) -> B {
        f(value)
    }
    pub fn combine<A, B, C>(a: A, b: B, f: impl FnOnce(A, B) -> C) -> C {
        f(a, b)
    }
    pub fn run<A, E, R>(env: R, f: impl FnOnce(R) -> Result<A, E>) -> Result<A, E> {
        f(env)
    }
}
impl<'a, A: 'a, E: 'a, R: 'a> FxPlan<'a, A, E, R> {
    pub fn run(&self, r: R) -> Result<A, E> {
        (self.run)(r)
    }
    pub fn map<B: 'a>(&self, f: impl Fn(A) -> B + 'a) -> FxPlan<'a, B, E, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).map(&f))
    }
    pub fn flat_map<B: 'a>(&self, f: impl Fn(A) -> Result<B, E> + 'a) -> FxPlan<'a, B, E, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).and_then(&f))
    }
    pub fn map_error<F: 'a>(&self, f: impl Fn(E) -> F + 'a) -> FxPlan<'a, A, F, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).map_err(&f))
    }
    pub fn recover<F: 'a>(&self, f: impl Fn(E) -> Result<A, F> + 'a) -> FxPlan<'a, A, F, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).or_else(&f))
    }
    pub fn catch_all(&self, f: impl Fn(E) -> A + 'a) -> FxPlan<'a, A, E, R> {
        let next = self.run.clone();
        Fx::make(move |r| Ok(next(r).unwrap_or_else(&f)))
    }
    pub fn provide<S: 'a>(&self, f: impl Fn(S) -> R + 'a) -> FxPlan<'a, A, E, S> {
        let next = self.run.clone();
        Fx::make(move |s| next(f(s)))
    }
    pub fn zip_with<B: 'a, C: 'a>(
        &self,
        right: FxPlan<'a, B, E, R>,
        f: impl Fn(A, B) -> C + 'a,
    ) -> FxPlan<'a, C, E, R>
    where
        R: Clone,
    {
        let next = self.run.clone();
        Fx::make(move |r: R| Ok(f(next(r.clone())?, right.run(r)?)))
    }
    pub fn filter_or_fail(
        &self,
        test: impl Fn(A) -> bool + 'a,
        err: impl Fn(A) -> E + 'a,
    ) -> FxPlan<'a, A, E, R>
    where
        A: Clone,
    {
        self.flat_map(move |x| if test(x.clone()) { Ok(x) } else { Err(err(x)) })
    }
    pub fn tap(&self, f: impl Fn(A) + 'a) -> FxPlan<'a, A, E, R>
    where
        A: Clone,
    {
        self.map(move |a| {
            f(a.clone());
            a
        })
    }
    pub fn ensuring(&self, f: impl Fn(R) + 'a) -> FxPlan<'a, A, E, R>
    where
        R: Clone,
    {
        let next = self.run.clone();
        Fx::make(move |r: R| {
            let out = next(r.clone());
            f(r);
            out
        })
    }
    pub fn fold<B>(&self, r: R, fail: impl FnOnce(E) -> B, ok: impl FnOnce(A) -> B) -> B {
        match self.run(r) {
            Ok(v) => ok(v),
            Err(e) => fail(e),
        }
    }
}
