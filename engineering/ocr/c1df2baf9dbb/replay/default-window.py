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
            if role in ('text','paragraph','static') and not name:
                try:name=a.get_text(0,-1)[:400]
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
    if not Atspi.is_initialized():Atspi.init()
    paths=[Path('/fixtures')/f'image-{i}.png' for i in range(3)]
    expected=['PAPER 719789','LOCAL 271571','']
    details={'test_input_hashes':{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},'normal_chooser_submissions':0,'observed_results':[],'screen_checks':[]}
    with (proof/'product.stdout').open('wb') as out,(proof/'product.stderr').open('wb') as err:
        app=subprocess.Popen(['/product/ptds-desktop'],stdout=out,stderr=err)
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
            entry=locate({'Report OCR (experimental)','识别报告（实验）'},duration=.7)
            if entry is None:
                menu=locate({'Import','导入'}, {'button','push button'},.6)
                if menu:
                    activate(menu);entry=locate({'Report OCR (experimental)','识别报告（实验）'},duration=2)
            if entry is None:
                details['status']='SOURCES_OPEN_OCR_ENTRY_UNAVAILABLE'
                details['screenshots']['sources.png']=screenshot('sources.png')
                return details
            activate(entry);time.sleep(.4);store('ocr-accessibility.json',public(names()))
            for p,text in zip(paths,expected,strict=True):
                picker=locate({'Choose File','Choose file','Choose Files','Browse…','选择文件'}, {'push button','button'},2)
                if picker is None:details['status']='OCR_FILE_CHOOSER_UNAVAILABLE';return details
                activate(picker);time.sleep(.5)
                subprocess.run(['xdotool','key','ctrl+l'],check=True);time.sleep(.18)
                subprocess.run(['xdotool','type',str(p)],check=True);subprocess.run(['xdotool','key','Return'],check=True)
                details['normal_chooser_submissions']+=1
                words={text} if text else {'No text was recognized. Try a clearer image.','本页未识别到文字，可尝试更清晰的图片。'}
                if locate(words,duration=10) is None:
                    details['status']='OCR_EXPECTED_TEXT_MISSING';store('last-accessibility.json',public(names()));return details
                details['observed_results'].append({'input':p.name,'text':text})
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
try:
    result=run();store('result.json',result);print(json.dumps({k:v for k,v in result.items() if k not in ['test_input_hashes','screenshots']}))
except Exception:
    store('harness-error.json',{'traceback':traceback.format_exc()});raise
