import {
  BarChart3,
  Clock,
  Code2,
  Flame,
  Folder,
  Gamepad2,
  Headphones,
  Music,
  PieChart,
  Puzzle,
  Sparkles,
  Trophy,
} from "lucide-react";

interface PluginIconProps {
  name: string;
  className?: string;
}

export function PluginIcon({ name, className = "h-4.5 w-4.5" }: PluginIconProps) {
  switch (name.toLowerCase()) {
    case "gamepad":
      return <Gamepad2 className={className} />;
    case "music":
      return <Music className={className} />;
    case "headphones":
      return <Headphones className={className} />;
    case "bar-chart":
      return <BarChart3 className={className} />;
    case "pie-chart":
      return <PieChart className={className} />;
    case "sparkles":
      return <Sparkles className={className} />;
    case "clock":
      return <Clock className={className} />;
    case "trophy":
      return <Trophy className={className} />;
    case "flame":
      return <Flame className={className} />;
    case "folder":
      return <Folder className={className} />;
    case "code":
      return <Code2 className={className} />;
    case "puzzle":
    default:
      return <Puzzle className={className} />;
  }
}
