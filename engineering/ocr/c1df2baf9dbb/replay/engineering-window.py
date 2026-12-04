"""Observe the installed product window and operate its ordinary file chooser on an isolated X display."""
import datetime, hashlib, json, os, signal, subprocess, time, traceback
from pathlib import Path
import gi
gi.require_version('Atspi','2.0')
from gi.repository import Atspi,GLib
proof=Path('/proof')
def store(name,value):(proof/name).write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n')
def names():
    result=[]
    def walk(a,depth):
        if a is None or depth>22 or len(result)>=450:return
        try:
            role=a.get_role_name();name=a.get_name() or ''
            visible=a.get_state_set().contains(Atspi.StateType.SHOWING)
            if not name and 'Text' in a.get_interfaces():
                try:name=Atspi.Text.get_text(a,0,-1)[:400]
                except Exception:pass
            result.append((role,name,visible,a))
            for n in range(min(a.get_child_count(),90)):walk(a.get_child_at_index(n),depth+1)
        except Exception:pass
    walk(Atspi.get_desktop(0),0)
    return result
def public(tree):return [[r,n,v] for r,n,v,a in tree if n or r in ('frame','document web','file chooser')]
def locate(values,roles=None,duration=5):
    till=time.monotonic()+duration
    while time.monotonic()<till:
        for r,n,v,a in names():
            if n in values and (roles is None or r in roles) and v:return a
        time.sleep(.22)
    return None
def activate(a):
    try:
        act=a.get_action_iface()
        if act is not None:
            for i in range(act.get_n_actions()):
                if act.get_action_name(i).lower() in ('press','click','activate','open','jump'):
                    if act.do_action(i):return
    except Exception:pass
    ext=a.get_component_iface().get_extents(Atspi.CoordType.SCREEN)
    assert ext.width>0 and ext.height>0
    subprocess.run(['xdotool','mousemove',str(ext.x+ext.width//2),str(ext.y+ext.height//2),'click','1'],check=True)
def window_listing():
    p=subprocess.run(['xwininfo','-root','-tree'],capture_output=True,text=True,timeout=3)
    return p.stdout
def screenshot(name):
    p=subprocess.run(['import','-window','root',str(proof/name)],capture_output=True,timeout=6)
    return p.returncode
def run():
    wm=subprocess.Popen(['xfwm4','--compositor=off'],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    time.sleep(.45)
    if not Atspi.is_initialized():Atspi.init()
    paths=[Path('/fixtures')/f'image-{i}.png' for i in range(3)]
    expected=['PAPER 719789','LOCAL 271571','']
    details={'test_input_hashes':{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},'normal_chooser_submissions':0,'observed_results':[],'screen_checks':[]}
    with (proof/'product.stdout').open('wb') as out,(proof/'product.stderr').open('wb') as err:
        def check_store(slots):
            proc=subprocess.run(['/fixture-prep','check'],input=slots,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=12)
            if proc.returncode:
                return {'exit':proc.returncode,'error':proc.stderr.decode(errors='replace')[:500]}
            return json.loads(proc.stdout)
        seed=subprocess.run(['/fixture-prep','seed'],stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=15)
        if seed.returncode:
            details.update(status='EMPTY_ENGINEERING_SPACE_CREATION_BLOCKED',seed_exit=seed.returncode,error=seed.stderr.decode(errors='replace')[:500])
            return details
        slots=seed.stdout
        details['engineering_space_before']=check_store(slots)
        if details['engineering_space_before']!={'observation_count':0,'store_closed':True}:
            details['status']='EMPTY_ENGINEERING_SPACE_CHECK_BLOCKED'
            return details
        app=subprocess.Popen(['/usr/bin/strace','-qq','-f','-e','trace=execve','-o','/tmp/product-exec.log','/product/ptds-desktop'],stdout=out,stderr=err,stdin=subprocess.PIPE)
        app.stdin.write(slots);app.stdin.close()
        try:
            deadline=time.monotonic()+17
            while app.poll() is None and time.monotonic()<deadline:
                tree=names()
                if any(n in ('Sources','数源','文件','Files') and v for _,n,v,_ in tree):break
                time.sleep(.25)
            tree=names();store('startup-accessibility.json',public(tree))
            win=window_listing();(proof/'windows.txt').write_text(win)
            details.update(process_exit_when_observed=app.poll(),window_listed=any('PTDS' in l for l in win.splitlines()),screenshots={})
            details['screenshots']['startup.png']=screenshot('startup.png')
            if not details['window_listed']:
                details['status']='NATIVE_WINDOW_START_BLOCKED'
                return details
            sources=locate({'Sources','数源'}, {'push button','button'},2)
            if sources is None:
                details['status']='NATIVE_WINDOW_VISIBLE_SOURCE_NAV_UNAVAILABLE'
                return details
            activate(sources);time.sleep(.6)
            route=names();store('sources-accessibility.json',public(route))
            entry=None
            waiting=time.monotonic()+24
            while time.monotonic()<waiting:
                entry=locate({'Report OCR (experimental)','识别报告（实验）'},duration=.4)
                if entry is not None:break
                menu=locate({'Import','导入'},{'button','push button'},.5)
                if menu is not None:
                    activate(menu);entry=locate({'Report OCR (experimental)','识别报告（实验）'},duration=3)
                    break
                time.sleep(.15)
            if entry is None:
                details['status']='SOURCES_OPEN_OCR_ENTRY_UNAVAILABLE'
                details['screenshots']['sources.png']=screenshot('sources.png')
                return details
            activate(entry);time.sleep(.4);store('ocr-accessibility.json',public(names()))
            for p,text in zip(paths,expected,strict=True):
                picker=locate({'Choose File','Choose file','Choose Files','Browse…','选择文件','选择报告 · PNG、JPEG，Mac 另支持 PDF 和 HEIC','Choose a report · PNG or JPEG, plus PDF and HEIC on Mac'}, {'push button','button'},2)
                if picker is None:details['status']='OCR_FILE_CHOOSER_UNAVAILABLE';return details
                before_count=len([line for line in Path('/tmp/product-exec.log').read_text().splitlines() if 'execve("/usr/bin/tesseract"' in line])
                activate(picker);time.sleep(.5)
                if not any(r in ('file chooser','dialog') and v for r,n,v,a in names()):
                    details['status']='GTK_CHOOSER_DID_NOT_OPEN';store('last-accessibility.json',public(names()));return details
                store('file-dialog-'+p.stem+'.json',public(names()))
                dialog=subprocess.check_output(['xdotool','search','--onlyvisible','--name','^Select File$'],text=True).strip().splitlines()[-1]
                subprocess.run(['xdotool','windowfocus','--sync',dialog],check=True,timeout=3)
                subprocess.run(['xdotool','key','ctrl+l'],check=True);time.sleep(.35)
                subprocess.run(['xdotool','type','--clearmodifiers','--delay','20',str(p)],check=True)
                time.sleep(.5);store('entered-'+p.stem+'.json',public(names()))
                subprocess.run(['xdotool','key','Return'],check=True);time.sleep(.55)
                if any(r=='file chooser' and n=='Select File' and v for r,n,v,a in names()):
                    action=locate({'Open'},{'button','push button'},.6)
                    if action:activate(action);time.sleep(.6)
                if any(r=='file chooser' and n=='Select File' and v for r,n,v,a in names()):
                    details['status']='GTK_CHOOSER_RETAINED';store('last-accessibility.json',public(names()));return details
                details['normal_chooser_submissions']+=1
                words={text} if text else {'No text was recognized. Try a clearer image.','本页未识别到文字，可尝试更清晰的图片。'}
                if locate(words,duration=10) is None:
                    details['status']='OCR_EXPECTED_TEXT_MISSING';store('last-accessibility.json',public(names()));return details
                tree=names()
                store('recognized-'+p.stem+'.json',public(tree))
                engines=[n for r,n,v,a in tree if v and ('tesseract' in n.lower() or 'vision' in n.lower())]
                stale=any(v and n in expected[:len(details['observed_results'])] and n for r,n,v,a in tree)
                if stale:
                    details['status']='PREVIOUS_RESULT_VISIBLE';return details
                if text:
                    control=locate({text},{'button','push button'},.6)
                    if control is None:details['status']='LINE_LOCATION_CONTROL_MISSING';return details
                    activate(control)
                details['screenshots'][p.stem+'.png']=screenshot(p.stem+'.png')
                selected_calls=[line for line in Path('/tmp/product-exec.log').read_text().splitlines() if 'execve("/usr/bin/tesseract"' in line][before_count:]
                details['observed_results'].append({'input':p.name,'text':text,'engine_display':engines,'previous_text_absent':True,'source_line_selected':bool(text),'ocr_exec':selected_calls})
            clear=locate({'清除预览','Clear preview'},{'button','push button'},1)
            if clear:
                activate(clear);time.sleep(.3)
                forbidden=set(expected[:2])|{'image-2.png · 1 / 1','识别文字','Recognized text','本页未识别到文字，可尝试更清晰的图片。','No text was recognized. Try a clearer image.'}
                cleared=names()
                details['cleared']=not any(v and n in forbidden for r,n,v,a in cleared)
                store('cleared.json',public(cleared))
            details['status']='NATIVE_WINDOW_THREE_IMAGES_RECOGNIZED'
            return details
        finally:
            if app.poll() is None:
                quit_button=locate({'Quit PTDS','退出 PTDS','Quit','退出'},roles={'button','push button'},duration=.6)
                if quit_button:
                    try:activate(quit_button);app.wait(timeout=3)
                    except Exception:pass
                if app.poll() is None:
                    app.terminate()
                    try:app.wait(timeout=4)
                    except subprocess.TimeoutExpired:app.kill();app.wait()
            details['final_process_exit']=app.returncode
            details['engineering_space_after']=check_store(slots)
try:
    result=run();store('result.json',result);print(json.dumps({k:v for k,v in result.items() if k not in ['test_input_hashes','screenshots']}))
except Exception:
    store('harness-error.json',{'traceback':traceback.format_exc()});raise
