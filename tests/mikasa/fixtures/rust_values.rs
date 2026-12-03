pub fn maybe(n: i64) -> Option<i64> {
    (n >= 0).then_some(n)
}

pub fn bump(value: Option<i64>) -> Option<i64> {
    value.map(|n| n + 1)
}

pub fn parse_num(text: &str) -> Result<i64, String> {
    text.parse::<i64>().map_err(|e| e.to_string())
}

pub fn bump_result(value: Result<i64, String>) -> Result<i64, String> {
    value.map(|n| n + 1)
}

pub fn upper(values: Vec<String>) -> Vec<String> {
    values.into_iter().map(|s| s.to_uppercase()).collect()
}

pub fn join(values: &[String]) -> String {
    values.join(",")
}

pub fn checksum(data: &[u8]) -> u64 {
    data.iter().map(|n| *n as u64).sum()
}

pub fn bytes() -> Vec<u8> {
    vec![1, 2, 255]
}

pub fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

pub fn invert(values: Vec<bool>) -> Vec<bool> {
    values.into_iter().map(|b| !b).collect()
}
