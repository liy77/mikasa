//! The whole jq language, for the filters the direct route does not cover.
use super::{Failure, Output, ResultRow};
use jaq_core::{
    data::JustLut,
    load::{Arena, File, Loader},
    unwrap_valr, Compiler, Ctx, Filter, Vars,
};
use jaq_json::{read, Val};
use serde_json::Value;

pub(super) struct Program(Filter<JustLut<Val>>);

impl Program {
    pub(super) fn new(code: &str) -> Result<Self, String> {
        let defs = jaq_core::defs()
            .chain(jaq_std::defs())
            .chain(jaq_json::defs());
        let funs = jaq_core::funs()
            .chain(jaq_std::funs())
            .chain(jaq_json::funs());
        let arena = Arena::default();
        let modules = Loader::new(defs)
            .load(&arena, File { code, path: () })
            .map_err(|_| "syntax error".to_owned())?;
        Compiler::default()
            .with_funs(funs)
            .compile(modules)
            .map(Self)
            .map_err(|errors| {
                let names: Vec<_> = errors
                    .iter()
                    .flat_map(|(_, list)| list.iter().map(|(name, _)| *name))
                    .collect();
                format!("undefined: {}", names.join(", "))
            })
    }

    pub(super) fn run(
        &self,
        value: &Value,
        sink: &mut dyn FnMut(Output<'_>) -> ResultRow,
    ) -> ResultRow {
        let text = serde_json::to_vec(value).map_err(|e| Failure::Input(e.to_string()))?;
        let input = read::parse_single(&text).map_err(|e| Failure::Input(e.to_string()))?;
        let ctx = Ctx::<JustLut<Val>>::new(&self.0.lut, Vars::new([]));
        for result in self.0.id.run((ctx, input)).map(unwrap_valr) {
            let value = result.map_err(|e| Failure::Program(e.to_string()))?;
            let value: Value = serde_json::from_str(&value.to_string())
                .map_err(|e| Failure::Program(e.to_string()))?;
            sink(Output::Value(&value))?;
        }
        Ok(())
    }
}
