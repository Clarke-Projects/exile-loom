use super::*;
use std::time::{Duration, Instant};
type Samples = Rc<RefCell<Vec<(usize, Duration, Duration, Duration)>>>;
struct Probe {
    tick: Cell<Option<(usize, Instant)>>,
    draws: Cell<Duration>,
    last: Cell<Option<Instant>>,
    rows: Samples,
}
thread_local! {static PROBE:RefCell<Option<Rc<Probe>>>=const{RefCell::new(None)};}
pub(super) fn timed<R>(draw: impl FnOnce() -> R) -> R {
    let v = PROBE.with(|p| p.borrow().clone());
    let Some(v) = v else { return draw() };
    let t = Instant::now();
    let r = draw();
    v.draws.set(v.draws.get() + t.elapsed());
    r
}
pub(super) fn install(area: &TreeCanvas, view: Rc<Cell<View>>, redraw: Rc<dyn Fn()>) {
    if std::env::var_os("PASSIVE_PERF").is_none() {
        return;
    }
    let v = Rc::new(Probe {
        tick: Cell::new(None),
        draws: Cell::new(Duration::ZERO),
        last: Cell::new(None),
        rows: Rc::new(RefCell::new(vec![])),
    });
    PROBE.with(|p| *p.borrow_mut() = Some(v.clone()));
    let step = Cell::new(0);
    let sweep = if std::env::var_os("PASSIVE_QA_WIDE_ZOOM").is_some() {
        0.72
    } else {
        0.35
    };
    area.add_tick_callback(move |widget,clock| {
        let i=step.get();
        if i==0 {
            let v=v.clone();
            clock.connect_after_paint(move |_| {
                if let Some((i,t))=v.tick.take(){
                    let now=Instant::now();
                    let gap=v.last.replace(Some(now)).map_or(Duration::ZERO,|p| now-p);
                    if (i%80)>=10 { v.rows.borrow_mut().push((i%240/80,v.draws.get(),t.elapsed(),gap)); }
                }
            });
        }
        if i>=240 {
            let rows=v.rows.borrow().clone();
            for phase in 0..3{
                let p:Vec<_>=rows.iter().filter(|(p,_,_,_)|*p==phase).copied().collect();
                fn p95(list:impl Iterator<Item=Duration>)->f64{
                    let mut a:Vec<_>=list.collect();a.sort();
                    a[((a.len() as f64*0.95).ceil() as usize).saturating_sub(1)].as_secs_f64()*1000.
                }
                println!("PASSIVE_PERF phase={} frames={} map={}x{} callback_p95_ms={:.3} tick_to_paint_p95_ms={:.3} after_paint_cadence_p95_ms={:.3}",
                    phase,p.len(),widget.width(),widget.height(),p95(p.iter().map(|r|r.1)),p95(p.iter().map(|r|r.2)),p95(p.iter().map(|r|r.3)));
            }
            return gtk::glib::ControlFlow::Break;
        }
        step.set(i+1);
        let phase=i/80;
        let x=i as f64*0.12;
        let zoom=match phase{0=>1.5+0.25*x.sin(),1=>4.8+sweep*x.cos(),_=>9.0+1.5*x.sin()};
        // Witch region plus realistic viewport motion, including repeated
        // upward/downward zoom changes inside each band.
        view.set(View{x:1400.*x.sin(),y:-3300.+1400.*x.cos(),zoom});
        v.draws.set(Duration::ZERO);
        v.tick.set(Some((i,Instant::now())));
        redraw();
        gtk::glib::ControlFlow::Continue
    });
}
#[test]
#[ignore = "uses an isolated GTK compositor with PASSIVE_PERF=1"]
fn native_passive_perf() {
    gtk::init().unwrap();
    let db = catalog::default_release();
    let p = page(
        &db,
        &serde_json::json!({"character_class":"Witch","ascendancy":"Infernalist",
        "tree":[{"id":"44871"},{"id":"56216"},{"id":"4739"},{"id":"18845"}]}),
    );
    let height = std::env::var("PASSIVE_QA_WINDOW_HEIGHT")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|n| (650..=1080).contains(n))
        .unwrap_or(1080);
    let win = gtk::Window::builder()
        .child(&p)
        .default_width(1920)
        .default_height(height)
        .build();
    win.present();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        let count = PROBE.with(|p| p.borrow().as_ref().map_or(0, |p| p.rows.borrow().len()));
        if count >= 210 {
            for _ in 0..6 {
                gtk::glib::MainContext::default().iteration(true);
            }
            win.close();
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("isolated viewport did not deliver the expected samples");
}
