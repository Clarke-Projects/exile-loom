use std::path::Path;
fn run() -> catalog::Result<()> {
    let root = Path::new(catalog::ROOT);
    let release = catalog::default_release();
    match std::env::args().nth(1).as_deref() {
        Some("build-data") => catalog::build_data(
            &root.join("../My build/poe2-data/poe2.sqlite"),
            &root.join("sources/official-tree.json.gz"),
            &release,
        )?,
        Some("verify") => catalog::verify(&release)?,
        Some("stage-layouts" | "verify-layouts") => {
            let path=std::env::args_os().nth(2).ok_or("Pass a class layout output directory.")?;
            let path=Path::new(&path);
            if std::env::args().nth(1).as_deref()==Some("stage-layouts") {
                catalog::layouts::stage(&release,path)?;
            } else {
                catalog::verify(&release)?;
                catalog::layouts::verify_derived(&release,path)?;
            }
            println!("Verified 12 class modules and five passive presentation layers: {}",path.display());
            return Ok(());
        }
        Some("audit-rows") => {
            catalog::verify(&release)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&catalog::semantic::fingerprints(&release)?)?
            );
            return Ok(());
        }
        _ => return Err("Usage: cargo xtask build-data | verify | audit-rows | stage-layouts DIR | verify-layouts DIR".into()),
    }
    println!("Verified seed catalog: {}", release.display());
    Ok(())
}
fn main() -> std::process::ExitCode {
    if let Err(e) = run() {
        eprintln!("{e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
