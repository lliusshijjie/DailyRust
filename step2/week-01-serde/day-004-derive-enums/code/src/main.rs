use w01_day004_derive_enums::matrix::run_matrix;

fn main() {
    for row in run_matrix() {
        let status = if row.ok { "OK " } else { "ERR" };
        println!("[{status}] {:<38} | {} -> {}", row.case, row.input, row.detail);
    }
}
