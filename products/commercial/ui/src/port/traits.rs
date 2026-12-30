use std::future::Future;
use std::pin::Pin;

use crate::plans::revise::ReviseInput;

use super::model::{CatalogError, CatalogWorkspace};

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, CatalogError>> + Send + 'a>>;

pub trait CatalogQuery: Send + Sync {
    fn catalog_workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace>;
}

pub trait CatalogCommand: Send + Sync {
    fn catalog_revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()>;
}

pub trait CatalogPort: Send + Sync {
    fn workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace>;
    fn revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()>;
}

impl<T: CatalogQuery + CatalogCommand> CatalogPort for T {
    fn workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace> {
        self.catalog_workspace()
    }

    fn revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()> {
        self.catalog_revise_plan(input, key)
    }
}
