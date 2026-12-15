// 第 44 课示例：PhantomData、类型状态与零大小类型
//
// 结构：① 原理验证 —— ZST 尺寸、PhantomData 尺寸、PhantomData 的 auto trait
//       ② 语法演示 —— 文件句柄 typestate、请求校验 typestate
//       ③ 应用实战 —— 连接状态机、零成本布局
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 44_phantomdata_typestate.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！

use std::marker::PhantomData;
use std::mem::size_of;
use std::rc::Rc;

struct Marker;

struct WithMarker {
    value: u32,
    _marker: PhantomData<u64>,
}

struct Tagged<T> {
    value: u32,
    _marker: PhantomData<T>,
}

// fn() -> T 让类型始终 Send + Sync（与 T 无关）
struct AlwaysSendSync {
    _marker: PhantomData<fn() -> Rc<()>>,
}

fn assert_send_sync<T: Send + Sync>() {}

// 文件句柄 typestate
struct Closed;
struct Open;

struct File<State> {
    name: &'static str,
    _state: PhantomData<State>,
}

impl File<Closed> {
    fn new(name: &'static str) -> Self {
        File {
            name,
            _state: PhantomData,
        }
    }

    fn open(self) -> File<Open> {
        File {
            name: self.name,
            _state: PhantomData,
        }
    }
}

impl File<Open> {
    fn read(&self) -> String {
        format!("read {} bytes", self.name.len())
    }

    fn close(self) -> File<Closed> {
        File {
            name: self.name,
            _state: PhantomData,
        }
    }
}

// 请求校验 typestate
struct Unvalidated;
struct Validated;

struct Request<State> {
    value: String,
    _state: PhantomData<State>,
}

impl Request<Unvalidated> {
    fn new(value: &str) -> Self {
        Request {
            value: value.to_string(),
            _state: PhantomData,
        }
    }

    fn validate(self) -> Result<Request<Validated>, String> {
        if self.value.contains(':') {
            Ok(Request {
                value: self.value,
                _state: PhantomData,
            })
        } else {
            Err(String::from("missing ':'"))
        }
    }
}

impl Request<Validated> {
    fn send(&self) -> String {
        format!("sent {}", self.value)
    }
}

// 连接状态机 typestate
struct Disconnected;
struct Connected;
struct Authenticated;

struct Connection<State> {
    name: String,
    _state: PhantomData<State>,
}

impl Connection<Disconnected> {
    fn new(name: &str) -> Self {
        Connection {
            name: name.to_string(),
            _state: PhantomData,
        }
    }

    fn connect(self) -> Connection<Connected> {
        Connection {
            name: self.name,
            _state: PhantomData,
        }
    }
}

impl Connection<Connected> {
    fn authenticate(self, token: &str) -> Result<Connection<Authenticated>, String> {
        if token == "secret" {
            Ok(Connection {
                name: self.name,
                _state: PhantomData,
            })
        } else {
            Err(String::from("bad token"))
        }
    }
}

impl Connection<Authenticated> {
    fn state(&self) -> String {
        format!("{}:authenticated", self.name)
    }
}

fn main() {
    // 构造所有 ZST 状态标记，避免 dead_code 警告
    let _markers = (
        Closed,
        Open,
        Unvalidated,
        Validated,
        Disconnected,
        Connected,
        Authenticated,
    );

    println!("===== 1. PRINCIPLES =====");

    // 1.1 ZST 与 PhantomData 都不占空间
    let marker = Marker;
    let with_marker = WithMarker {
        value: 1,
        _marker: PhantomData,
    };
    println!(
        "sizes={} {} {} {}",
        size_of::<()>(),
        size_of::<PhantomData<u64>>(),
        size_of::<Marker>(),
        size_of::<WithMarker>()
    );
    // 预测：sizes=0 0 0 4

    // 1.2 泛型标记不影响布局
    let tagged = Tagged::<u64> {
        value: 2,
        _marker: PhantomData,
    };
    println!("tagged={}", size_of::<Tagged<u64>>());
    // 预测：tagged=4

    // 1.3 PhantomData<fn() -> T> 不传递 T 的 Send/Sync
    assert_send_sync::<AlwaysSendSync>();
    println!("marker_ok=true");
    // 预测：marker_ok=true
    let _ = (marker, with_marker.value, tagged.value);

    println!("===== 2. SYNTAX =====");

    // 2.1 文件句柄：只有 Open 状态才能 read，close 消费 self
    let file = File::new("data.txt");
    let file = file.open();
    let text = file.read();
    let _closed = file.close();
    println!("file={}", text);
    // 预测：file=read 8 bytes

    // 2.2 请求校验：Unvalidated -> Validated
    let request = Request::new("alice:30");
    let request = request.validate().unwrap();
    println!("request={}", request.send());
    // 预测：request=sent alice:30

    println!("===== 3. APPLICATION =====");

    // 3.1 连接状态机：Disconnected -> Connected -> Authenticated
    let connection = Connection::new("db").connect();
    let connection = connection.authenticate("secret").unwrap();
    println!("state={}", connection.state());
    // 预测：state=db:authenticated

    // 3.2 状态标记是 ZST，布局与数据字段相同
    println!(
        "same_layout={}",
        size_of::<Connection<Authenticated>>() == size_of::<String>()
    );
    // 预测：same_layout=true
}
