// Native Rust counterpart of Astra's statically specialized Fx call graphs.
// The lifetime keeps borrowed captures alive without requiring 'static.
pub struct Fx;

/// An owned allocation. Moving out consumes the box, dropping it releases T.
pub struct FxBox<T>(Box<T>);
impl<T> FxBox<T> {
    pub fn take(self) -> T {
        *self.0
    }
}

struct HeapGuard(FxHeap, Option<i64>);
impl Drop for HeapGuard {
    fn drop(&mut self) {
        match self.1 {
            Some(mark) => {
                heap_dispatch(self.0.handle, 254, mark, 0);
            }
            None => {
                self.0.close();
            }
        }
    }
}
impl Fx {
    pub fn boxed<T>(value: T) -> FxBox<T> {
        FxBox(Box::new(value))
    }
    pub fn scoped<T>(body: impl FnOnce(FxHeap) -> T) -> T {
        let guard = HeapGuard(FxHeap::open(), None);
        body(guard.0)
    }
    pub fn region<T>(heap: FxHeap, body: impl FnOnce(FxHeap) -> T) -> T {
        let guard = HeapGuard(heap, Some(heap_dispatch(heap.handle, 253, 0, 0)));
        body(guard.0)
    }
}
// Owned functions and plans can be returned and shared without borrowing
// the factory stack. Local plans can still borrow shorter-lived inputs.
pub type FxPlan<A, E, R> = LocalFxPlan<'static, A, E, R>;
pub struct FxFn<A, B>(std::rc::Rc<dyn Fn(A) -> B>);
impl<A, B> FxFn<A, B> {
    pub fn call(&self, a: A) -> B {
        (self.0)(a)
    }
}
impl<A, B> Clone for FxFn<A, B> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl Fx {
    pub fn recursive<A: 'static, B: 'static>(
        f: impl Fn(&FxFn<A, B>, A) -> B + 'static,
    ) -> FxFn<A, B> {
        // A weak back edge keeps the callback alive only during invocation.
        type Callback<A, B> = std::rc::Rc<dyn Fn(A) -> B>;
        let weak = std::rc::Rc::new(std::cell::OnceCell::<std::rc::Weak<dyn Fn(A) -> B>>::new());
        let slot = weak.clone();
        let run: Callback<A, B> = std::rc::Rc::new(move |x| {
            let this = FxFn(
                slot.get()
                    .and_then(std::rc::Weak::upgrade)
                    .expect("active Fx callback"),
            );
            f(&this, x)
        });
        let _ = weak.set(std::rc::Rc::downgrade(&run));
        FxFn(run)
    }
    pub fn closure<A, B>(f: impl Fn(A) -> B + 'static) -> FxFn<A, B> {
        FxFn(std::rc::Rc::new(f))
    }
}
pub struct LocalFxPlan<'a, A, E, R> {
    run: std::rc::Rc<dyn Fn(R) -> Result<A, E> + 'a>,
}
impl Fx {
    pub fn make<'a, A, E, R>(f: impl Fn(R) -> Result<A, E> + 'a) -> LocalFxPlan<'a, A, E, R> {
        LocalFxPlan {
            run: std::rc::Rc::new(f),
        }
    }
    pub fn access<'a, A, E, R>(f: impl Fn(R) -> A + 'a) -> LocalFxPlan<'a, A, E, R> {
        Fx::make(move |r| Ok(f(r)))
    }
    pub fn succeed<'a, A: Clone + 'a, E, R>(v: A) -> LocalFxPlan<'a, A, E, R> {
        Fx::make(move |_| Ok(v.clone()))
    }
    pub fn fail<'a, A, E: Clone + 'a, R>(e: E) -> LocalFxPlan<'a, A, E, R> {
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
impl<'a, A: 'a, E: 'a, R: 'a> LocalFxPlan<'a, A, E, R> {
    pub fn run(&self, r: R) -> Result<A, E> {
        (self.run)(r)
    }
    pub fn map<B: 'a>(&self, f: impl Fn(A) -> B + 'a) -> LocalFxPlan<'a, B, E, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).map(&f))
    }
    pub fn flat_map<B: 'a>(&self, f: impl Fn(A) -> Result<B, E> + 'a) -> LocalFxPlan<'a, B, E, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).and_then(&f))
    }
    pub fn map_error<F: 'a>(&self, f: impl Fn(E) -> F + 'a) -> LocalFxPlan<'a, A, F, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).map_err(&f))
    }
    pub fn recover<F: 'a>(&self, f: impl Fn(E) -> Result<A, F> + 'a) -> LocalFxPlan<'a, A, F, R> {
        let next = self.run.clone();
        Fx::make(move |r| next(r).or_else(&f))
    }
    pub fn catch_all(&self, f: impl Fn(E) -> A + 'a) -> LocalFxPlan<'a, A, E, R> {
        let next = self.run.clone();
        Fx::make(move |r| Ok(next(r).unwrap_or_else(&f)))
    }
    pub fn provide<S: 'a>(&self, f: impl Fn(S) -> R + 'a) -> LocalFxPlan<'a, A, E, S> {
        let next = self.run.clone();
        Fx::make(move |s| next(f(s)))
    }
    pub fn zip_with<B: 'a, C: 'a>(
        &self,
        right: LocalFxPlan<'a, B, E, R>,
        f: impl Fn(A, B) -> C + 'a,
    ) -> LocalFxPlan<'a, C, E, R>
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
    ) -> LocalFxPlan<'a, A, E, R>
    where
        A: Clone,
    {
        self.flat_map(move |x| if test(x.clone()) { Ok(x) } else { Err(err(x)) })
    }
    pub fn tap(&self, f: impl Fn(A) + 'a) -> LocalFxPlan<'a, A, E, R>
    where
        A: Clone,
    {
        self.map(move |a| {
            f(a.clone());
            a
        })
    }
    pub fn ensuring(&self, f: impl Fn(R) + 'a) -> LocalFxPlan<'a, A, E, R>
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
