"""13H. Load the exported HTML entrypoint. Only host state and the Tauri transport are substituted."""
import base64
import hashlib
import json
import re
import subprocess
import traceback
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

assets, fixtures, proof = map(Path, ("/assets", "/fixtures", "/proof"))
cases = json.loads((fixtures / "expected.json").read_bytes())[:3]
calls, native, outside, errors, route_checks, selections = [], [], [], [], [], []
assets_served = set()

def sha(data):
    return hashlib.sha256(data).hexdigest()

def save(name, value):
    (proof / name).write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n")

def read_pixels(encoded):
    data = base64.b64decode(encoded, validate=True)
    assert 20 < len(data) <= 20 + 2048**2
    width, height = int.from_bytes(data[16:18], "big"), int.from_bytes(data[18:20], "big")
    assert width * height == len(data) - 20
    trace = proof / f"exec-{len(native)+1}.log"
    run = subprocess.run(["/usr/bin/strace","-f","-qq","-e","trace=execve","-o",str(trace),"/recognize"],
                         input=data,capture_output=True,timeout=40)
    if run.returncode:
        raise RuntimeError(f"recognizer exited {run.returncode}: {run.stderr.decode()[:500]} {run.stdout.decode()[:180]}")
    execs = [ln for ln in trace.read_text().splitlines() if 'execve("/usr/bin/tesseract",' in ln and re.search(r'= 0\s*$',ln)]
    assert len(execs) == 1, trace.read_text()
    result = json.loads(run.stdout)
    native.append({"width":width,"height":height,"grayscale_sha256":sha(data[20:]),"engine_execs":len(execs),
                   "argv":["/usr/bin/tesseract","stdin","stdout","-l","eng","--psm","6","-c","tessedit_create_tsv=1"],
                   "driver_exit":run.returncode,"result":result})
    return result

def serve(route):
    url = urlsplit(route.request.url)
    if url.hostname != "fixture.invalid":
        outside.append(route.request.url)
        return route.abort()
    path = url.path.lstrip("/") or "index.html"
    if path == "favicon.ico":
        return route.fulfill(status=204, body="")
    assert Path(path).name == path
    target = assets / path
    mime = {".js":"text/javascript",".css":"text/css",".json":"application/json",".html":"text/html"}.get(target.suffix)
    assert target.is_file() and mime, path
    assets_served.add(path)
    headers = {"Content-Security-Policy":Path("/policy.txt").read_text().strip()} if path == "index.html" else {}
    return route.fulfill(content_type=mime,headers=headers,body=target.read_bytes())

bridge = """
window.__TAURI__={core:{invoke:async function(name,args){
  const arg=(name==='connect_action' ? args.action : null);
  await window.readCall(name,arg);
  if(name==='ui_language' && args.language===null) return 'en';
  if(name==='ui_mode' && args.mode===null) return 'consumer';
  if(name==='ui_theme' && args.theme===null) return 'auto';
  if(name==='joint_mode') return 'OFF';
  if(name==='connect_state') return {busy:false,file_imports:true,bundled_csv:false,
      state:{synthetic:true,catalog_revision:'1',catalog_delivery:null,allowed_actions:[]}};
  if(name==='connect_action' && arg==='CATALOG_DELIVERY') return null;
  if(name!=='report_ocr_pixels') throw Error('Unexpected host command '+name);
  if(!(args instanceof Uint8Array)) throw Error('Expected a binary OCR packet');
  let s=''; for(let i=0;i<args.length;i+=16384)s+=String.fromCharCode(...args.subarray(i,i+16384));
  return window.nativeRead(btoa(s));
}}};
"""
def observe():
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path="/usr/lib/chromium/chromium",headless=True)
        ctx = browser.new_context(locale="en-US",viewport={"width":1050,"height":720}, service_workers="block")
        ctx.route("**/*",serve)
        page = ctx.new_page()
        page.set_default_timeout(10000)
        page.on("pageerror",lambda e:errors.append(str(e)))
        page.expose_function("readCall",lambda name,arg:calls.append({"name":name,"action":arg}))
        page.expose_function("nativeRead",read_pixels)
        page.add_init_script(bridge)
        for key,filename in [("__PTDS_MESSAGES__","messages.json"),("__PTDS_DOMAINS__","observation-domains.json")]:
            page.add_init_script("Object.defineProperty(globalThis,"+json.dumps(key)+",{value:"+(assets/filename).read_text()+",writable:false,configurable:false});")
        page.goto("http://fixture.invalid/#sources")
        def report():
            page.get_by_role("button",name="Sources",exact=True).click()
            expect(page.get_by_role("heading",name="Files",exact=True)).to_be_visible()
            page.get_by_role("button",name="Import",exact=True).click()
            page.get_by_role("button",name="Report OCR (experimental)",exact=True).click()
            expect(page.get_by_role("heading",name="Experimental report OCR",exact=True)).to_be_visible()
        def empty_preview():
            expect(page.locator("#content [data-ocr-result], #content canvas")).to_have_count(0)
            assert page.locator("#content input[type=file]").evaluate("e=>e.files.length") == 0
        def origin_state():
            return page.evaluate("async()=>({local:Object.keys(localStorage).sort(),session:Object.keys(sessionStorage).sort(),indexedDB:typeof indexedDB.databases==='function'?(await indexedDB.databases()).map(d=>d.name).sort():null})")
        report()
        empty_preview()
        before=origin_state()
        route_checks.append("served the exported index.html and main.js; Sources -> Files -> Import -> Report OCR")
        for n, case in enumerate(cases):
            data=(fixtures/case["fixture"]).read_bytes()
            assert sha(data)==case["sha256"]
            with page.expect_file_chooser() as choice:
                page.locator("#content input[type=file]").click()
            choice.value.set_files({"name":"same-report.png","mimeType":"image/png","buffer":data})
            result=page.locator("#content [data-ocr-result]")
            expect(result).to_contain_text("Tesseract (eng)",timeout=16000)
            assert len(native)==n+1
            rows=native[n]["result"]["lines"]
            expected=case["expected"]
            assert [r["text"] for r in rows]==([expected] if expected else [])
            expect(page.locator("#content").get_by_role("button",name=re.compile(r"\bsave\b",re.I))).to_have_count(0)
            item={"fixture":case["fixture"],"png_sha256":sha(data),"picker_filename":"same-report.png","expected":expected,"save_buttons":0}
            if expected:
                line=result.get_by_role("button",name=expected,exact=True)
                expect(line).to_be_visible()
                canvas=page.locator("#content canvas")
                initial=canvas.evaluate("c=>c.toDataURL()")
                line.click()
                assert canvas.evaluate("c=>c.toDataURL()")!=initial
                check=result.get_by_role("checkbox",name="Checked against source")
                expect(check).not_to_be_checked()
                check.check()
                expect(check).to_be_checked()
                item.update(rendered_text=expected,source_location_highlight=True,review_check_is_window_local=True)
                if n==0:
                    page.screenshot(path=str(proof/"preview.png"))
                    page.get_by_role("button",name="Back",exact=True).click()
                    report()
                    empty_preview()
                    route_checks.append("leave and re-enter discarded the first preview")
                else:
                    page.reload()
                    report()
                    empty_preview()
                    route_checks.append("reload and re-enter discarded the second preview")
            else:
                expect(result).to_contain_text("No text was recognized.")
                assert not rows
                page.get_by_role("button",name="Clear preview",exact=True).click()
                empty_preview()
                item.update(rendered_text="",blank_no_text_notice=True,cleared=True)
            selections.append(item)
        assert len(native)==3 and len({v["grayscale_sha256"] for v in native})==3
        assert not outside and not errors
        allowed={"ui_language","ui_mode","ui_theme","joint_mode","connect_state","connect_action","report_ocr_pixels"}
        assert all(c["name"] in allowed and (c["name"]!="connect_action" or c["action"]=="CATALOG_DELIVERY") for c in calls)
        assert sum(c["name"]=="report_ocr_pixels" for c in calls)==3
        assert all(name in assets_served for name in ["index.html","main.js","catalog_ui.js","sources_ui.js","report_view.js","experimental_report.js"])
        after=origin_state()
        assert before==after
        save("result.json",{"status":"PASS","browser":browser.version,"route_checks":route_checks,"file_selections":selections,
                            "native":native,"host_calls":calls,"store_mutating_calls":0,"product_store_connected":False,
                            "origin_storage_names_before":before,"origin_storage_names_after":after,"external_browser_requests":outside,
                            "page_errors":errors,"served_assets":sorted(assets_served)})
        print(json.dumps({"selections":len(selections),"readings":[[l["text"] for l in x["result"]["lines"]] for x in native],
                          "tesseract_execs":sum(x["engine_execs"] for x in native),"store_mutating_calls":0,"browser":browser.version}))
        ctx.close()
        browser.close()

try:
    observe()
except Exception:
    save("failure.json",{"error":traceback.format_exc(),"native":native,"host_calls":calls,"page_errors":errors,
                         "external_browser_requests":outside,"assets":sorted(assets_served),"route_checks":route_checks})
    raise
