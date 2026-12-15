import {TONES,TONE_VOLUME,type SoundKind} from "./prefs";

/** Web mode: plays the tone with WebAudio (generated, no files). The desktop app uses the system sound of its OS
 * notification instead (see notify.ts), so nothing plays twice there. Browsers may keep audio suspended until the user
 * has interacted with the page once; then the tone is skipped silently. */
let context:AudioContext|null=null;
export function playTone(kind:SoundKind):boolean{
  try{
    const Ctor=window.AudioContext??(window as unknown as {webkitAudioContext?:typeof AudioContext}).webkitAudioContext;
    if(!Ctor)return false;
    context??=new Ctor();
    if(context.state==="suspended")void context.resume().catch(()=>{});
    const now=context.currentTime;
    for(const [frequency,start,length] of TONES[kind]){
      const osc=context.createOscillator(),gain=context.createGain();
      osc.type="sine";osc.frequency.value=frequency;
      gain.gain.setValueAtTime(0.0001,now+start);
      gain.gain.exponentialRampToValueAtTime(TONE_VOLUME,now+start+0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001,now+start+length);
      osc.connect(gain).connect(context.destination);
      osc.start(now+start);osc.stop(now+start+length+0.02);
    }
    return true;
  }catch{return false}
}
