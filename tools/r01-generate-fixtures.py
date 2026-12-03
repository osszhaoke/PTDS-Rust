#!/usr/bin/env python3
"""Explicit non-medical synthetic vectors, no legacy or personal sources."""
import datetime,hashlib,json,pathlib
RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R01-Synthetic-Run-01')
HEADER='metric_id,value_state,value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,trust_basis,note\n'
def generate(n,path):
 assert n in [1000,10000];base=datetime.datetime(2026,1,1,tzinfo=datetime.timezone.utc);rows=[]
 for i in range(n):
  metric,value,unit=('EXAMPLE.DURATION','1500','ms') if i%2==0 else ('EXAMPLE.LENGTH','123.45','cm');at=(base+datetime.timedelta(seconds=i)).isoformat().replace('+00:00','Z');rows.append(f'{metric},EXACT,{value},{unit},INSTANT,{at},,,SYNTHETIC,UNASSESSED,,\n')
 data=(HEADER+''.join(rows)).encode()
 if path.exists():assert path.read_bytes()==data
 else:
  with path.open('xb') as f:f.write(data)
 return {'records':n,'sha256':hashlib.sha256(data).hexdigest(),'bytes':len(data),'path':str(path),'expected_duration':'1.5','expected_length':'1.2345'}
if __name__=='__main__':print(json.dumps([generate(n,RUN/'fixtures'/f'scale-{n}.csv') for n in [1000,10000]]))
