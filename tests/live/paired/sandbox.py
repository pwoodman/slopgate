"""Offline CPython WASI. Only the stdlib and one test directory are preopened read-only."""
import json, sys, tempfile, re
from pathlib import Path
from sources import D, EXERCISES
sys.path.insert(0,str(D/"deps"))
import wasmtime as w

class Judge:
    def __init__(self):
        cfg=w.Config()
        cfg.consume_fuel=True
        self.e=w.Engine(cfg)
        self.mod=w.Module.from_file(self.e,str(D/"wasi/python.wasm"))
        self.link=w.Linker(self.e)
        self.link.define_wasi()

    def test(self,exercise,source,public=None,*,details=False,trace_cases=()):
        stem=exercise.replace("-","_")
        name=stem+"_test.py"
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp)
            (root/(stem+".py")).write_text(source,encoding="utf8")
            (root/name).write_bytes(public if public is not None else (D/exercise/name).read_bytes())
            cfg=w.WasiConfig()
            cfg.preopen_dir(str(D/"wasi/lib"),"/lib",False)
            cfg.preopen_dir(temp,"/work",False)
            cfg.env=[("PYTHONHOME","/"),("PYTHONPATH","/work"),("PYTHONHASHSEED","1")]
            if trace_cases:
                (root/"_slopgate_trace.py").write_bytes(Path(__file__).with_name("trace_state.py").read_bytes())
                cfg.argv=["python","-B","-S","/work/_slopgate_trace.py",stem,*trace_cases]
            else:
                cfg.argv=["python","-B","-S","-m","unittest",*(["-v"] if details else []),stem+"_test"]
            out=bytearray()
            def collect(chunk):
                out.extend(chunk[:max(0,24000-len(out))])
                return len(chunk)
            cfg.stderr_custom=collect
            trace_output=bytearray()
            if trace_cases:
                def collect_trace(chunk):
                    trace_output.extend(chunk[:max(0,32000-len(trace_output))])
                    return len(chunk)
                cfg.stdout_custom=collect_trace
            store=w.Store(self.e)
            store.set_fuel(40_000_000_000)
            store.set_limits(memory_size=160*1024*1024)
            store.set_wasi(cfg)
            status=0
            try:
                self.link.instantiate(store,self.mod).exports(store)["_start"](store)
            except w.ExitTrap as ex:
                status=ex.code
            except w.Trap as err:
                out.extend(str(err)[-320:].encode())
                status=-1
            finally:
                store.close()
            log=out.decode(errors="replace")
            count=re.search(r"Ran (\d+) tests?",log)
            result=dict(**({"log":log} if details else {}),exit=status,count=int(count[1]) if count else 0,
                        green=status==0 and bool(count) and log.strip().endswith("OK"),tail=log[-650:])
            if trace_cases:
                try:
                    traces=json.loads(trace_output)
                except (ValueError, UnicodeError):
                    traces={}
                result["trace"]=traces if isinstance(traces,dict) and set(traces)==set(trace_cases) else {}
            return result

if __name__=="__main__":
    j=Judge()
    for ex in EXERCISES:
        print(ex,j.test(ex,(D/ex/".meta/example.py").read_text(encoding="utf8")),flush=True)
