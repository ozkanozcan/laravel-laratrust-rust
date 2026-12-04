//! A Laravel Rust application with the Laratrust provider and a protected route. It only builds the application;
//! see the README for the `User` type and `laravel migrate`.

use laravel::prelude::*;
use laravel_laratrust::integration::LaratrustServiceProvider;

fn main() {
    let _application = Application::configure().with_providers(|providers| {
        providers.add(LaratrustServiceProvider);
    });

    println!("registered LaratrustServiceProvider; run `laravel migrate` to create the tables");
}
