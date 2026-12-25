// Rust-transpiled counterpart to the checked native Node.js facade.
// The process capture implementation is appended from std/host_process.rs.
#[allow(non_snake_case)]
pub struct JavaScript {
    path: std::cell::RefCell<Option<String>>,
    error: i64,
}

pub struct JsResult {
    capture: std::cell::RefCell<Option<__mikasa_host_process::CapturedProcess>>,
    error: i64,
}

fn js_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.is_empty() || bytes.len() > 4096 || bytes.contains(&0) {
        return false;
    }
    if cfg!(windows) {
        bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\')
    } else {
        bytes[0] == b'/'
    }
}

#[allow(non_snake_case)]
impl JavaScript {
    pub fn withExecutable(executable: &str) -> Self {
        let valid = js_absolute(executable);
        Self {
            path: std::cell::RefCell::new(valid.then(|| executable.to_owned())),
            error: if valid { -7 } else { -1 },
        }
    }

    pub fn valid(&self) -> bool {
        self.path.borrow().is_some()
    }

    pub fn close(&self) -> i64 {
        if self.path.borrow_mut().take().is_some() {
            0
        } else {
            self.error
        }
    }

    fn run(
        &self,
        script: &str,
        argument: Option<&str>,
        input: &[u8],
        timeout_ms: i64,
        file: bool,
    ) -> JsResult {
        let path = self.path.borrow();
        let Some(executable) = path.as_ref() else {
            return JsResult::error(self.error);
        };
        if !(1..=60_000).contains(&timeout_ms) {
            return JsResult::error(-1);
        }
        if script.len() > 32768
            || argument.is_some_and(|arg| arg.len() > 32768)
            || input.len() > 65536
        {
            return JsResult::error(-9);
        }
        if script.as_bytes().contains(&0)
            || argument.is_some_and(|arg| arg.as_bytes().contains(&0))
            || (file && script.is_empty())
            || !js_absolute(executable)
        {
            return JsResult::error(-1);
        }
        let mut argv = vec![executable.clone()];
        if file {
            argv.extend(["--".to_owned(), script.to_owned()]);
            if let Some(arg) = argument {
                argv.push(arg.to_owned());
            }
        } else {
            argv.extend(["--eval".to_owned(), script.to_owned()]);
            if let Some(arg) = argument {
                argv.extend(["--".to_owned(), arg.to_owned()]);
            }
        }
        if argv.iter().map(|a| a.len()).sum::<usize>() + argv.len() - 1 > 65536 {
            return JsResult::error(-9);
        }
        match __mikasa_host_process::capture(&argv, timeout_ms, Some(input)) {
            Ok(capture) => JsResult {
                capture: std::cell::RefCell::new(Some(capture)),
                error: -7,
            },
            Err(error) => JsResult::error(error),
        }
    }

    pub fn eval(&self, script: &str, timeout_ms: i64) -> JsResult {
        self.run(script, None, &[], timeout_ms, false)
    }

    pub fn evalWithArg(&self, script: &str, argument: &str, timeout_ms: i64) -> JsResult {
        self.run(script, Some(argument), &[], timeout_ms, false)
    }

    pub fn runFile(&self, script_path: &str, argument: &str, timeout_ms: i64) -> JsResult {
        self.run(script_path, Some(argument), &[], timeout_ms, true)
    }

    pub fn evalJson(&self, expression: &str, input_json: &str, timeout_ms: i64) -> JsResult {
        if !self.valid() {
            return JsResult::error(self.error);
        }
        if expression.len() > 32000 || input_json.len() > 65536 {
            return JsResult::error(-9);
        }
        let script = format!("const input=JSON.parse(require('node:fs').readFileSync(0,'utf8'));const result=({expression});process.stdout.write(JSON.stringify(result));");
        self.run(&script, None, input_json.as_bytes(), timeout_ms, false)
    }

    pub fn evalBytes(&self, script: &str, bytes: Vec<i64>, timeout_ms: i64) -> JsResult {
        if !self.valid() {
            return JsResult::error(self.error);
        }
        if bytes.len() > 65536 {
            return JsResult::error(-9);
        }
        let Ok(input) = bytes
            .into_iter()
            .map(u8::try_from)
            .collect::<Result<Vec<_>, _>>()
        else {
            return JsResult::error(-1);
        };
        self.run(script, None, &input, timeout_ms, false)
    }
}

#[allow(non_snake_case)]
impl JsResult {
    fn error(error: i64) -> Self {
        Self {
            capture: std::cell::RefCell::new(None),
            error,
        }
    }

    pub fn valid(&self) -> bool {
        self.capture.borrow().is_some()
    }

    pub fn status(&self) -> i64 {
        self.capture
            .borrow()
            .as_ref()
            .map_or(self.error, |capture| capture.status)
    }

    pub fn stdoutLen(&self) -> i64 {
        self.capture
            .borrow()
            .as_ref()
            .map_or(self.error, |capture| capture.stdout.len() as i64)
    }

    pub fn stderrLen(&self) -> i64 {
        self.capture
            .borrow()
            .as_ref()
            .map_or(self.error, |capture| capture.stderr.len() as i64)
    }

    fn bytes(&self, stream: i64, offset: i64, maximum: i64) -> Result<Vec<u8>, String> {
        let capture = self.capture.borrow();
        let capture = capture.as_ref().ok_or("js: invalid result")?;
        let data = if stream == 0 {
            &capture.stdout
        } else {
            &capture.stderr
        };
        if !(0..=32768).contains(&maximum) || offset < 0 || offset > data.len() as i64 {
            return Err("js: invalid output range".into());
        }
        let start = offset as usize;
        let end = (start + maximum as usize).min(data.len());
        Ok(data[start..end].to_vec())
    }

    pub fn stdoutBytes(&self, offset: i64, maximum: i64) -> Result<Vec<i64>, String> {
        Ok(self
            .bytes(0, offset, maximum)?
            .into_iter()
            .map(i64::from)
            .collect())
    }

    pub fn stderrBytes(&self, offset: i64, maximum: i64) -> Result<Vec<i64>, String> {
        Ok(self
            .bytes(1, offset, maximum)?
            .into_iter()
            .map(i64::from)
            .collect())
    }

    fn text_status(&self, stream: i64, count: i64) -> i64 {
        if count < 0 {
            return count;
        }
        if count > 32768 {
            return -9;
        }
        if self
            .bytes(stream, 0, count)
            .ok()
            .is_some_and(|bytes| std::str::from_utf8(&bytes).is_ok())
        {
            0
        } else {
            -10
        }
    }

    pub fn stdoutTextStatus(&self) -> i64 {
        self.text_status(0, self.stdoutLen())
    }

    pub fn stderrTextStatus(&self) -> i64 {
        self.text_status(1, self.stderrLen())
    }

    pub fn stdoutText(&self) -> String {
        self.bytes(0, 0, self.stdoutLen())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default()
    }

    pub fn stderrText(&self) -> String {
        self.bytes(1, 0, self.stderrLen())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default()
    }

    pub fn close(&self) -> i64 {
        if self.capture.borrow_mut().take().is_some() {
            0
        } else {
            self.error
        }
    }
}
