using System;
using System.IO;
using System.Reflection;
using System.Windows.Forms;
using System.Security.Cryptography;
using System.Diagnostics;
class Setup {
 static string Hash(string file){using(var sha=SHA256.Create())using(var s=File.OpenRead(file))return BitConverter.ToString(sha.ComputeHash(s)).Replace("-","");}
 static void Extract(string name,string dir){using(var s=Assembly.GetExecutingAssembly().GetManifestResourceStream(name))using(var target=File.Create(Path.Combine(dir,name)))s.CopyTo(target);}
 static void Install(string path,bool rollback){
  Directory.CreateDirectory(path);
  var exe=Path.Combine(path,"DevPilot.exe");var backup=exe+".previous";
  var stage=Directory.CreateDirectory(Path.Combine(path,Guid.NewGuid().ToString("N"))).FullName;
  var next=Path.Combine(stage,"DevPilot.exe");
  if(rollback){if(!File.Exists(backup))throw new Exception("没有可恢复的旧版本");File.Copy(backup,next);}
  else{Extract("DevPilot.exe",stage);Extract("digest",stage);if(Hash(next)!=File.ReadAllText(Path.Combine(stage,"digest")).Trim())throw new Exception("安装包校验失败");File.Delete(Path.Combine(stage,"digest"));}
  if(File.Exists(exe)){
   if(Hash(exe)!=Hash(next))File.Replace(next,exe,backup);else File.Delete(next);
  }else File.Move(next,exe);
  Directory.Delete(stage);
  if(!rollback){Extract("README.md",path);Extract("Lucide-LICENSE.txt",path);}
 }
 [STAThread] static int Main(string[] args){
  bool test=args.Length==2 && args[0]=="--extract-test";
  try{
   if(test){var path=Path.GetFullPath(args[1]);if(Directory.Exists(path))throw new Exception();Install(path,false);var f=Path.Combine(path,"DevPilot.exe");string hash=Hash(f);File.WriteAllText(f,"fixture");Install(path,false);Install(path,true);if(File.ReadAllText(f)!="fixture")return 2;Install(path,true);if(Hash(f)!=hash)return 3;return 0;}
   string dir=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),@"Programs\DevPilot");
   var canRollback=File.Exists(Path.Combine(dir,"DevPilot.exe.previous"));
   var answer=MessageBox.Show("请先从托盘退出正在运行的 DevPilot。\n安装目录　"+dir+"\n\n是　安装或升级 DevPilot"+(canRollback?"\n否　恢复上一次安装的程序":""),"DevPilot 安装与回滚",canRollback?MessageBoxButtons.YesNoCancel:MessageBoxButtons.YesNo,MessageBoxIcon.Information);
   if(answer==DialogResult.Cancel||(!canRollback&&answer!=DialogResult.Yes))return 0;
   Install(dir,answer==DialogResult.No);
   var exe=Path.Combine(dir,"DevPilot.exe");
   var type=Type.GetTypeFromProgID("WScript.Shell");dynamic shell=Activator.CreateInstance(type);
   dynamic link=shell.CreateShortcut(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs),"DevPilot.lnk"));link.TargetPath=exe;link.WorkingDirectory=dir;link.Save();
   MessageBox.Show("已完成，请从开始菜单打开 DevPilot。","DevPilot");return 0;
  }catch(Exception ex){if(!test)MessageBox.Show(ex.Message,"安装失败");return 1;}
 }
}
