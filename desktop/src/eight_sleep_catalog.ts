import {developerMode} from './interface_mode.js';
import {dom,t} from './catalog_common.js';
import {domainIcon,type Domain} from './observation_domain.js';
import {site} from './device_regions.js';
import {button} from './catalog_common.js';

export function eightCatalogue(){
  const panel=dom('details');panel.append(dom('summary',t('指标与来源','Measures and sources')));
  const fields:[Domain,string,string,string][]=[
    ['physiology','每日睡眠、心率','Daily sleep and heart rate','get_sleep_days'],
    ['bed','本人床侧','Your bed side','get_device_status'],
    ['bed','当前温控档位（−10 至 +10）','Current temperature level (−10 to +10)','get_temperature_settings']
  ];
  for(const [domain,zh,en,tool] of fields){
    const row=dom('div',undefined,'metric-definition');row.append(domainIcon(domain),dom('strong',t(zh,en)));if(developerMode())row.append(dom('small',tool));panel.append(row);
  }
  panel.append(dom('p',t('室内空气、床面实测和皮肤温度按账号实际返回的字段及单位分别记录。','Air, measured bed surface and skin temperatures each require a corresponding field and unit in the account response.')),
    button(t('来源 · Eight Sleep 官方说明','Source · Eight Sleep documentation'),()=>site('eight_help')));
  return panel;
}

