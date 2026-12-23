//! A program that has no syntax or structure errors.

use workload::model::Program;
use workload::{Diagnostic, ParseMode, Tree};

pub(crate) struct ValidProgram {
    source: String,
    tree: Tree,
    model: Program,
}

impl ValidProgram {
    pub(crate) fn parse(source: String, mode: ParseMode) -> Result<Self, Vec<Diagnostic>> {
        let parse = workload::parse_with_mode(&source, mode);
        let model = Program::from_tree(&parse.tree);
        let mut errors = parse.errors;
        errors.extend(model.structure_errors());
        if errors.is_empty() {
            Ok(Self {
                source,
                tree: parse.tree,
                model,
            })
        } else {
            errors.sort_by_key(|error| (error.line, error.column));
            Err(errors)
        }
    }

    pub(crate) fn source(&self) -> &str {
        &self.source
    }

    pub(crate) fn tree(&self) -> &Tree {
        &self.tree
    }

    pub(crate) fn model(&self) -> &Program {
        &self.model
    }
}
